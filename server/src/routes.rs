use std::{path::Path, sync::Arc};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRef, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware,
    routing::any,
};
use chrono::{DateTime, Utc};
use sentry::types::Dsn;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::{SetResponseHeader, SetResponseHeaderLayer},
    trace::TraceLayer,
};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    activity, appointments,
    audio::AudioKey,
    auth, call_log,
    carriers::{AdsCarrier, FaxCarrier, SmsCarrier},
    clock,
    error::{AppError, ErrorBody},
    fax::{self, FaxService},
    finance, inbox, mail, monitoring, numbers, people, records, reports, retention, seed, settings,
    texting, tracking, two_step,
    voice::{self, Voice},
};

const SECURITY_HEADERS: [(&str, &str); 4] = [
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "same-origin"),
    // El micrófono es para el teléfono del navegador.
    (
        "permissions-policy",
        "microphone=(self), camera=(), geolocation=()",
    ),
];

#[derive(OpenApi)]
#[openapi(info(title = "RC Connect", description = "API interna de RC Connect"))]
struct ApiDoc;

#[derive(Serialize, ToSchema)]
struct Health {
    status: &'static str,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
struct Organization {
    id: Uuid,
    name: String,
    timezone: String,
    default_locale: String,
    locations: Vec<String>,
}

#[derive(Serialize, ToSchema)]
struct Overview {
    now: DateTime<Utc>,
    organizations: Vec<Organization>,
}

#[derive(Deserialize, ToSchema)]
struct AdvanceClock {
    #[schema(minimum = 1, maximum = 86400)]
    seconds: i64,
}

#[derive(Serialize, ToSchema)]
struct ClockState {
    now: DateTime<Utc>,
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub demo_mode: bool,
    /// Sin centralita, la aplicación funciona igual pero sin teléfono.
    pub voice: Option<Arc<Voice>>,
    /// Sin clave para guardar los documentos no hay fax.
    pub fax: Option<Arc<FaxService>>,
    /// Por dónde salen los mensajes de texto.
    pub sms: SmsCarrier,
    /// A quién se avisa de las llamadas que trajo un anuncio.
    pub ads: AdsCarrier,
    pub sentry_web: Option<Arc<str>>,
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

#[utoipa::path(get, path = "/api/health", responses(
    (status = OK, body = Health),
    (status = SERVICE_UNAVAILABLE, body = Health),
))]
async fn health(State(pool): State<PgPool>) -> (StatusCode, Json<Health>) {
    match sqlx::query("SELECT 1").execute(&pool).await {
        Ok(_) => (StatusCode::OK, Json(Health { status: "ok" })),
        Err(error) => {
            tracing::warn!(?error, "la base de datos no responde");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(Health {
                    status: "database_unavailable",
                }),
            )
        }
    }
}

/// Adónde avisa la web de sus errores.
#[derive(Serialize, ToSchema)]
struct Monitoring {
    /// Sin dirección no se envía nada. No es un secreto: solo permite enviar avisos.
    dsn: Option<String>,
    environment: &'static str,
}

#[utoipa::path(get, path = "/api/monitoring", responses((status = OK, body = Monitoring)))]
async fn web_monitoring(State(state): State<AppState>) -> Json<Monitoring> {
    Json(Monitoring {
        dsn: state.sentry_web.as_deref().map(Into::into),
        environment: if state.demo_mode {
            "demo"
        } else {
            "production"
        },
    })
}

#[utoipa::path(get, path = "/api/demo/overview", responses(
    (status = OK, body = Overview),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
async fn overview(State(pool): State<PgPool>) -> Result<Json<Overview>, AppError> {
    let now = sqlx::query_scalar("SELECT now FROM demo_clock")
        .fetch_one(&pool)
        .await?;
    let organizations = sqlx::query_as(
        "SELECT o.id, o.name, o.timezone, o.default_locale,
                COALESCE(array_agg(l.name ORDER BY l.id) FILTER (WHERE l.id IS NOT NULL), '{}') AS locations
         FROM organizations o LEFT JOIN locations l ON l.organization_id = o.id
         WHERE o.is_demo
         GROUP BY o.id ORDER BY o.id",
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(Overview { now, organizations }))
}

#[utoipa::path(post, path = "/api/demo/clock/advance", request_body = AdvanceClock, responses(
    (status = OK, body = ClockState),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
async fn advance_clock(
    State(pool): State<PgPool>,
    Json(body): Json<AdvanceClock>,
) -> Result<Json<ClockState>, AppError> {
    let step = clock::step(body.seconds)?;
    let now = sqlx::query_scalar("UPDATE demo_clock SET now = now + $1 RETURNING now")
        .bind(step)
        .fetch_one(&pool)
        .await?;
    // Si con el avance ha pasado un lunes, sale el informe de la semana.
    reports::send_due(&pool).await?;
    Ok(Json(ClockState { now }))
}

#[utoipa::path(post, path = "/api/demo/reset", responses(
    (status = NO_CONTENT),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
async fn reset(State(state): State<AppState>) -> Result<StatusCode, AppError> {
    seed::reset(&state.pool).await?;
    if let Some(voice) = &state.voice {
        voice.store.clear().await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
struct DemoPerson {
    name: String,
    email: String,
    is_platform_admin: bool,
    memberships: Vec<auth::Membership>,
}

#[derive(Serialize, ToSchema)]
struct DemoPeople {
    /// Contraseña pública de las personas inventadas; fuera del modo demo no sirve.
    password: &'static str,
    people: Vec<DemoPerson>,
}

#[utoipa::path(get, path = "/api/demo/people", responses(
    (status = OK, body = DemoPeople),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
async fn demo_people(State(pool): State<PgPool>) -> Result<Json<DemoPeople>, AppError> {
    let users: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT id, name, email, is_platform_admin FROM users WHERE is_demo ORDER BY id",
    )
    .fetch_all(&pool)
    .await?;
    let mut people = Vec::with_capacity(users.len());
    for (id, name, email, is_platform_admin) in users {
        people.push(DemoPerson {
            name,
            email,
            is_platform_admin,
            memberships: auth::memberships(&pool, id).await?,
        });
    }
    Ok(Json(DemoPeople {
        password: seed::PASSWORD,
        people,
    }))
}

fn api(demo_mode: bool) -> OpenApiRouter<AppState> {
    let router = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health))
        .routes(routes!(web_monitoring))
        .routes(routes!(auth::login))
        .routes(routes!(auth::logout))
        .routes(routes!(auth::me))
        .routes(routes!(auth::lock))
        .routes(routes!(auth::unlock))
        .routes(routes!(two_step::start))
        .routes(routes!(two_step::confirm))
        .routes(routes!(two_step::off))
        .routes(routes!(auth::change_password))
        .routes(routes!(auth::forgot))
        .routes(routes!(people::people, people::add))
        .routes(routes!(people::set_access))
        .routes(routes!(people::reset_password))
        .routes(routes!(records::contacts))
        .routes(routes!(records::contact))
        .routes(routes!(records::caller))
        .routes(routes!(finance::campaigns))
        .routes(routes!(finance::locations))
        .routes(routes!(finance::ledger))
        .routes(routes!(finance::import))
        .routes(routes!(finance::offer))
        .routes(routes!(finance::set_cost))
        .routes(routes!(records::recording_audio))
        .routes(routes!(activity::activity))
        .routes(routes!(activity::contact_events))
        .routes(routes!(records::platform_organizations))
        .routes(routes!(numbers::platform_clinics))
        .routes(routes!(numbers::set_numbers))
        .routes(routes!(call_log::calls))
        .routes(routes!(call_log::call))
        .routes(routes!(call_log::correct))
        .routes(routes!(reports::set_tags))
        .routes(routes!(reports::weekly))
        .routes(routes!(inbox::tasks))
        .routes(routes!(inbox::task))
        .routes(routes!(inbox::act))
        .routes(routes!(settings::clinics, settings::add_clinic))
        .routes(routes!(settings::set_clinic))
        .routes(routes!(retention::retention))
        .routes(routes!(retention::preview))
        .routes(routes!(retention::set_retention))
        .routes(routes!(texting::conversations))
        .routes(routes!(texting::open_thread))
        .routes(routes!(texting::write))
        .routes(routes!(fax::faxes))
        .routes(routes!(appointments::agenda_clinics))
        .routes(routes!(appointments::live_call))
        .routes(routes!(appointments::agenda, appointments::book))
        .routes(routes!(appointments::reschedule))
        .routes(routes!(appointments::set_status))
        .routes(routes!(appointments::missed))
        .routes(routes!(fax::file))
        .routes(routes!(fax::file_under))
        // Un documento pesa más que cualquier otra petición.
        .merge(
            OpenApiRouter::new()
                .routes(routes!(fax::send))
                .layer(DefaultBodyLimit::max(fax::MAX_BYTES + 1024)),
        )
        .routes(routes!(tracking::visit))
        .routes(routes!(tracking::numbers))
        .routes(routes!(voice::phone))
        .routes(routes!(voice::voicemail))
        .routes(routes!(voice::recording));
    if !demo_mode {
        return router;
    }
    router
        .routes(routes!(overview))
        .routes(routes!(advance_clock))
        .routes(routes!(reset))
        .routes(routes!(demo_people))
        .routes(routes!(call_log::simulate))
        .routes(routes!(call_log::simulate_morning))
        .routes(routes!(voice::demo_caller))
        .routes(routes!(texting::demo_texts))
        .routes(routes!(texting::demo_reply))
        .routes(routes!(fax::demo_receive))
        .routes(routes!(mail::demo_emails))
        .routes(routes!(tracking::demo_conversions))
        .routes(routes!(reports::demo_send))
}

pub fn openapi_json() -> anyhow::Result<String> {
    Ok(api(true).split_for_parts().1.to_pretty_json()?)
}

pub fn app(
    pool: PgPool,
    demo_mode: bool,
    voice: Option<Voice>,
    sentry_web: Option<Dsn>,
    web_dir: &Path,
) -> Router {
    app_with(
        pool,
        demo_mode,
        voice,
        sentry_web,
        web_dir,
        FaxCarrier::Demo,
        SmsCarrier::Demo,
    )
}

/// La aplicación, con los proveedores por los que salen los faxes y los mensajes de las clínicas de verdad.
#[allow(clippy::too_many_arguments, reason = "solo la llama el arranque")]
pub fn app_with(
    pool: PgPool,
    demo_mode: bool,
    voice: Option<Voice>,
    sentry_web: Option<Dsn>,
    web_dir: &Path,
    fax_carrier: FaxCarrier,
    sms_carrier: SmsCarrier,
) -> Router {
    // La página solo puede conectarse a esta aplicación, a su centralita y a donde avisa de sus errores.
    let connect = voice.as_ref().map_or("", |voice| &voice.ws_url);
    let errors = sentry_web
        .as_ref()
        .map(|dsn| format!("{}://{}", dsn.scheme(), dsn.host()))
        .unwrap_or_default();
    let policy = format!(
        "default-src 'self'; connect-src 'self' {connect} {errors}; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"
    );
    let policy =
        HeaderValue::from_str(&policy).expect("una dirección de la configuración no es válida");
    // Los documentos se guardan con la clave de los audios. La demo sin centralita usa una pública.
    let key = voice
        .as_ref()
        .map(|voice| voice.store.key.clone())
        .or_else(|| demo_mode.then(AudioKey::demo));
    let fax = key.map(|key| {
        Arc::new(FaxService {
            key,
            carrier: fax_carrier,
        })
    });
    let (router, _) = api(demo_mode).split_for_parts();
    let index = ServeFile::new(web_dir.join("index.html"));
    // La página se pide siempre de nuevo: guardada, seguiría apuntando a archivos que ya no existen.
    let pages = SetResponseHeader::if_not_present(
        ServeDir::new(web_dir).fallback(index),
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    // Qué compilación de la página se sirve. Una pestaña abierta la compara con la suya.
    let version = std::fs::read_to_string(web_dir.join("version.txt"))
        .ok()
        .and_then(|text| HeaderValue::from_str(text.trim()).ok());
    let mut app = router
        .route("/api/{*rest}", any(|| async { StatusCode::NOT_FOUND }))
        .layer(middleware::from_fn(monitoring::watch))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-app-version"),
            version,
        ))
        // Nada de la API se guarda en el navegador: puede llevar datos de personas.
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .with_state(AppState {
            pool,
            demo_mode,
            voice: voice.map(Arc::new),
            fax,
            sms: sms_carrier,
            ads: AdsCarrier::Demo,
            // La biblioteca escribe «clave:@» cuando no hay contraseña.
            sentry_web: sentry_web.map(|dsn| dsn.to_string().replacen(":@", "@", 1).into()),
        })
        .fallback_service(pages);
    for (name, value) in SECURITY_HEADERS {
        app = app.layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        ));
    }
    app.layer(SetResponseHeaderLayer::overriding(
        header::CONTENT_SECURITY_POLICY,
        policy,
    ))
    .layer(TraceLayer::new_for_http())
}
