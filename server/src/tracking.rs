//! Números por origen. Cada clínica tiene un número para sus anuncios, otro para su ficha de
//! Google y unos cuantos que se reparten entre quienes visitan su web. Por el número marcado se
//! sabe de dónde viene cada llamada, y a Google Ads se le avisa de las que trajo un anuncio.

use axum::{Json, extract::State, http::header, response::IntoResponse};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::Permission,
    auth::CurrentUser,
    carriers::{AdCall, AdsCarrier, Delivery},
    clock,
    error::{AppError, ErrorBody},
    monitoring,
};

/// Lo más largo que se guarda de cada dato de una visita.
const MAX_TEXT: usize = 200;
/// Cuánto tiempo después de ver un número se sigue contando la llamada como de ese visitante.
const VISIT_MINUTES: i32 = 60;
/// Cuántos avisos se envían de una vez.
const BATCH: i64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Source {
    GoogleAds,
    /// La ficha de la clínica en Google.
    GoogleProfile,
    /// Cualquier otra visita a la web.
    Website,
    /// El número que Google enseña junto al anuncio, con la dirección de la clínica.
    LocationExtension,
    /// El número que la clínica pone en su página o sus anuncios de Facebook.
    Facebook,
}

/// Lo que cuenta la web de la clínica de quien la está viendo. Nada que identifique a la persona.
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct Visit {
    /// La clave pública de la clínica.
    site: String,
    gclid: Option<String>,
    utm_source: Option<String>,
    utm_medium: Option<String>,
    utm_campaign: Option<String>,
}

fn tidy(text: Option<String>) -> Result<Option<String>, AppError> {
    match text.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) if text.chars().count() > MAX_TEXT => {
            Err(AppError::Invalid("un dato de la visita es demasiado largo"))
        }
        Some(text) => Ok(Some(text.to_owned())),
    }
}

impl Visit {
    fn tidied(self) -> Result<Self, AppError> {
        Ok(Self {
            site: tidy(Some(self.site))?.ok_or(AppError::NotFound)?,
            gclid: tidy(self.gclid)?,
            utm_source: tidy(self.utm_source)?,
            utm_medium: tidy(self.utm_medium)?,
            utm_campaign: tidy(self.utm_campaign)?,
        })
    }

    /// De dónde viene. Un clic de Google Ads manda sobre todo lo demás.
    fn source(&self) -> Source {
        let is = |value: &Option<String>, names: &[&str]| {
            value
                .as_deref()
                .is_some_and(|value| names.contains(&value.to_ascii_lowercase().as_str()))
        };
        let paid = is(&self.utm_medium, &["cpc", "ppc", "paid", "paidsearch"]);
        if self.gclid.is_some() || (paid && is(&self.utm_source, &["google", "adwords"])) {
            Source::GoogleAds
        } else if is(
            &self.utm_source,
            &["gmb", "gbp", "google_business_profile", "googlemybusiness"],
        ) {
            Source::GoogleProfile
        } else {
            Source::Website
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct Assigned {
    /// El número que debe enseñar la web a este visitante.
    number: String,
}

/// La web de una clínica pregunta qué número enseñar. La llama cualquiera, desde cualquier
/// página: por eso no devuelve más que un número y no guarda nada del visitante.
#[utoipa::path(post, path = "/api/public/visits",
    request_body(content = Visit, content_type = "text/plain"),
    responses(
        (status = OK, body = Assigned),
        (status = NOT_FOUND, body = ErrorBody),
        (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
    ))]
pub async fn visit(
    State(pool): State<PgPool>,
    // Como texto: así el navegador no pregunta antes de enviarlo desde otra página.
    body: String,
) -> Result<impl IntoResponse, AppError> {
    let visit: Visit =
        serde_json::from_str(&body).map_err(|_| AppError::Invalid("no se entiende la visita"))?;
    let visit = visit.tidied()?;
    let source = visit.source();
    let mut tx = pool.begin().await?;
    let now = clock::now(&mut tx).await?;
    // El que lleva más tiempo sin enseñarse. Si la clínica no tiene número para ese origen, uno de la web.
    let number: Option<String> = sqlx::query_scalar(
        "SELECT t.number FROM tracking_numbers t JOIN locations l ON l.id = t.location_id
         WHERE l.site_key = $1 AND t.source IN ($2, 'website')
         ORDER BY t.source = $2 DESC,
                  (SELECT max(v.at) FROM web_visits v WHERE v.number = t.number) NULLS FIRST,
                  t.number
         LIMIT 1",
    )
    .bind(&visit.site)
    .bind(source)
    .fetch_optional(&mut *tx)
    .await?;
    let number = number.ok_or(AppError::NotFound)?;
    sqlx::query(
        "INSERT INTO web_visits (number, source, ad_campaign, gclid, at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&number)
    .bind(source)
    .bind(&visit.utm_campaign)
    .bind(&visit.gclid)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    // Pasado un día, una visita ya no explica ninguna llamada.
    sqlx::query("DELETE FROM web_visits WHERE at < $1 - interval '1 day'")
        .bind(now)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((
        [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
        Json(Assigned { number }),
    ))
}

/// Anota por qué número entró la llamada. Si es uno de origen, la persona queda con esa campaña
/// cuando no tenía ninguna, y lo que vino de un anuncio se deja listo para avisar a Google Ads.
/// Repetirlo no cambia nada.
pub async fn attribute(
    tx: &mut PgConnection,
    call_id: Uuid,
    dialed: &str,
    caller: Option<&str>,
    at: DateTime<Utc>,
) -> sqlx::Result<()> {
    let found: Option<(Source, String)> =
        sqlx::query_as("SELECT source, campaign FROM tracking_numbers WHERE number = $1")
            .bind(dialed)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((source, campaign)) = found else {
        return Ok(());
    };
    // La última persona a la que la web enseñó ese número, si fue hace poco.
    let seen: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT ad_campaign, gclid FROM web_visits
         WHERE number = $1 AND at <= $2 AND at > $2 - make_interval(mins => $3)
         ORDER BY at DESC, id DESC LIMIT 1",
    )
    .bind(dialed)
    .bind(at)
    .bind(VISIT_MINUTES)
    .fetch_optional(&mut *tx)
    .await?;
    let (ad_campaign, gclid) = seen.unwrap_or_default();
    let new = sqlx::query(
        "INSERT INTO call_sources (call_id, number, source, campaign, ad_campaign, gclid)
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (call_id) DO NOTHING",
    )
    .bind(call_id)
    .bind(dialed)
    .bind(source)
    .bind(&campaign)
    .bind(&ad_campaign)
    .bind(&gclid)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !new {
        return Ok(());
    }
    // Lo primero que se supo de la persona es lo que cuenta.
    sqlx::query(
        "UPDATE contacts SET campaign = $2
         WHERE id = (SELECT contact_id FROM calls WHERE id = $1) AND campaign IS NULL",
    )
    .bind(call_id)
    .bind(&campaign)
    .execute(&mut *tx)
    .await?;
    if source == Source::GoogleAds {
        sqlx::query(
            "INSERT INTO ad_conversions (call_id, gclid, caller, at) VALUES ($1, $2, $3, $4)",
        )
        .bind(call_id)
        .bind(&gclid)
        .bind(caller)
        .bind(at)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Waiting {
    call_id: Uuid,
    gclid: Option<String>,
    caller: Option<String>,
    at: DateTime<Utc>,
}

/// Envía a Google Ads lo que esté esperando. Lo que el proveedor no llega a contestar se queda
/// esperando para la vez siguiente. Devuelve cuántos avisos quedaron resueltos.
pub async fn report_pending(pool: &PgPool, carrier: AdsCarrier) -> anyhow::Result<usize> {
    let mut tx = pool.begin().await?;
    // Dos copias de la aplicación no envían el mismo aviso.
    let waiting: Vec<Waiting> = sqlx::query_as(
        "SELECT call_id, gclid, caller, at FROM ad_conversions
         WHERE status = 'pending' ORDER BY at LIMIT $1 FOR UPDATE SKIP LOCKED",
    )
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    let mut done = 0;
    for row in waiting {
        let call = AdCall {
            gclid: row.gclid.as_deref(),
            caller: row.caller.as_deref(),
            at: row.at,
        };
        let status = match carrier.report(&call).await {
            Ok(Delivery::Sent) => "sent",
            Ok(Delivery::Failed) => "failed",
            Err(error) => {
                tracing::warn!(?error, "no se pudo avisar a Google Ads");
                monitoring::report("anuncios", &monitoring::name_of(&error));
                continue;
            }
        };
        sqlx::query(
            "UPDATE ad_conversions SET status = $2, reported_at = now() WHERE call_id = $1",
        )
        .bind(row.call_id)
        .bind(status)
        .execute(&mut *tx)
        .await?;
        done += 1;
    }
    tx.commit().await?;
    Ok(done)
}

/// Una clínica y la clave que lleva el código de su web.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Site {
    location_id: Uuid,
    location: String,
    site_key: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TrackingNumber {
    number: String,
    location_id: Uuid,
    location: String,
    source: Source,
    campaign: String,
    calls: i64,
    /// De esas llamadas, las que ya sabe Google Ads.
    reported: i64,
    /// Las que Google Ads todavía no sabe, o no quiso.
    unreported: i64,
    last_call_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct NumberList {
    sites: Vec<Site>,
    numbers: Vec<TrackingNumber>,
}

/// Los números por origen y cuántas llamadas ha traído cada uno. Sin nada de quien llamó.
#[utoipa::path(get, path = "/api/numbers", responses(
    (status = OK, body = NumberList),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn numbers(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<NumberList>, AppError> {
    let scope = user.scope(Permission::SeeCampaigns)?;
    let sites = sqlx::query_as(
        "SELECT l.id AS location_id, l.name AS location, l.site_key FROM locations l
         WHERE l.site_key IS NOT NULL AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY l.organization_id, l.id",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&pool)
    .await?;
    let numbers = sqlx::query_as(
        "SELECT t.number, l.id AS location_id, l.name AS location, t.source, t.campaign,
                count(s.call_id) AS calls,
                count(a.call_id) FILTER (WHERE a.status = 'sent') AS reported,
                count(a.call_id) FILTER (WHERE a.status <> 'sent') AS unreported,
                max(k.started_at) AS last_call_at
         FROM tracking_numbers t
         JOIN locations l ON l.id = t.location_id
         LEFT JOIN call_sources s ON s.number = t.number
         LEFT JOIN calls k ON k.id = s.call_id
         LEFT JOIN ad_conversions a ON a.call_id = s.call_id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         GROUP BY t.number, l.id
         ORDER BY l.organization_id, l.id, t.source, t.number",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(NumberList { sites, numbers }))
}

/// Un aviso a Google Ads, sin quién llamó.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct DemoConversion {
    campaign: String,
    location: String,
    /// Llevaba el clic del anuncio.
    has_click: bool,
    at: DateTime<Utc>,
    /// pending, sent o failed.
    status: String,
}

/// En la demo no se avisa a nadie: aquí se ve lo que se habría enviado.
#[utoipa::path(get, path = "/api/demo/conversions", responses(
    (status = OK, body = Vec<DemoConversion>),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
pub async fn demo_conversions(
    State(pool): State<PgPool>,
) -> Result<Json<Vec<DemoConversion>>, AppError> {
    let found = sqlx::query_as(
        "SELECT s.campaign, l.name AS location, a.gclid IS NOT NULL AS has_click, a.at, a.status
         FROM ad_conversions a
         JOIN call_sources s ON s.call_id = a.call_id
         JOIN calls k ON k.id = a.call_id
         JOIN locations l ON l.id = k.location_id
         JOIN organizations o ON o.id = k.organization_id
         WHERE o.is_demo ORDER BY a.at DESC, a.call_id LIMIT 20",
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(gclid: &str, source: &str, medium: &str) -> Visit {
        let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        Visit {
            site: "clinica".into(),
            gclid: some(gclid),
            utm_source: some(source),
            utm_medium: some(medium),
            utm_campaign: None,
        }
    }

    #[test]
    fn el_origen_sale_del_clic_y_de_las_etiquetas_de_la_direccion() {
        for (gclid, source, medium, expected) in [
            ("abc", "", "", Source::GoogleAds),
            // El clic manda aunque la dirección diga otra cosa.
            ("abc", "gmb", "organic", Source::GoogleAds),
            ("", "Google", "CPC", Source::GoogleAds),
            ("", "google", "organic", Source::Website),
            ("", "facebook", "cpc", Source::Website),
            ("", "gmb", "", Source::GoogleProfile),
            ("", "GBP", "organic", Source::GoogleProfile),
            ("", "", "", Source::Website),
        ] {
            assert_eq!(
                visit(gclid, source, medium).source(),
                expected,
                "{gclid} {source} {medium}"
            );
        }
    }

    #[test]
    fn una_visita_se_guarda_limpia_y_sin_datos_enormes() {
        let tidied = Visit {
            gclid: Some("  abc ".into()),
            utm_source: Some("   ".into()),
            ..visit("", "", "")
        }
        .tidied()
        .unwrap();
        assert_eq!(
            (tidied.gclid.as_deref(), tidied.utm_source),
            (Some("abc"), None)
        );
        let long = Visit {
            utm_campaign: Some("x".repeat(MAX_TEXT + 1)),
            ..visit("", "", "")
        };
        assert!(long.tidied().is_err());
        assert!(Visit::default().tidied().is_err());
    }
}
