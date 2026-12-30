//! El informe de la semana de cada clínica: llamadas, de dónde vinieron, citas y quién atendió.
//! Se ve en la aplicación y llega por correo cada lunes. Solo lleva totales: nada de pacientes.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc, Weekday};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, types::Json as Jsonb};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{Permission, Scope},
    auth::CurrentUser,
    clock,
    error::{AppError, ErrorBody},
    mail,
    tracking::Source,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Tag {
    AppointmentRequested,
    AppointmentBooked,
}

#[derive(Deserialize, ToSchema)]
pub struct Tags {
    tags: Vec<Tag>,
}

/// Deja la llamada con esas etiquetas y ninguna más. La pone quien puede ver la llamada.
#[utoipa::path(put, path = "/api/calls/{id}/tags", params(("id" = Uuid, Path)), request_body = Tags, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn set_tags(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Tags>,
) -> Result<StatusCode, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let mut tx = pool.begin().await?;
    let call: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT k.organization_id, k.location_id, k.contact_id
         FROM calls k
         WHERE k.id = $1 AND EXISTS (
             SELECT 1 FROM unnest($2::uuid[], $3::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = k.organization_id
               AND (s.location_id IS NULL OR s.location_id = k.location_id))",
    )
    .bind(id)
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_optional(&mut *tx)
    .await?;
    let (organization_id, location_id, contact_id) = call.ok_or(AppError::NotFound)?;
    let now = clock::now(&mut tx).await?;
    for tag in [Tag::AppointmentRequested, Tag::AppointmentBooked] {
        let wanted = body.tags.contains(&tag);
        let changed = if wanted {
            add_tag(&mut tx, id, tag, Some(user.id), now).await?
        } else {
            sqlx::query("DELETE FROM call_tags WHERE call_id = $1 AND tag = $2")
                .bind(id)
                .bind(tag)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                > 0
        };
        // Guardar lo que ya estaba no es un cambio.
        if changed {
            sqlx::query(
                "INSERT INTO access_log (organization_id, location_id, contact_id, user_id, at, kind, detail)
                 VALUES ($1, $2, $3, $4, $5, 'call_tag', $6)",
            )
            .bind(organization_id)
            .bind(location_id)
            .bind(contact_id)
            .bind(user.id)
            .bind(now)
            .bind(serde_json::json!({ "tag": tag, "removed": !wanted }))
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Quien la puso primero es quien consta. Dice si la llamada no la tenía ya.
pub async fn add_tag(
    tx: &mut PgConnection,
    call_id: Uuid,
    tag: Tag,
    user_id: Option<Uuid>,
    at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    let added = sqlx::query(
        "INSERT INTO call_tags (call_id, tag, user_id, at) VALUES ($1, $2, $3, $4)
         ON CONFLICT (call_id, tag) DO NOTHING",
    )
    .bind(call_id)
    .bind(tag)
    .bind(user_id)
    .bind(at)
    .execute(tx)
    .await?;
    Ok(added.rows_affected() > 0)
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SourceLine {
    /// Vacío: no entró por un número de origen.
    source: Option<Source>,
    calls: i64,
    lost: i64,
    /// De esas llamadas, las que acabaron en cita.
    booked: i64,
}

/// Las citas de la semana, solo en las clínicas con la agenda encendida. Solo totales.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct AgendaTotals {
    /// Agendadas esta semana unidas a una llamada: durante ella, después o desde la bandeja.
    from_calls: i64,
    /// Agendadas esta semana sin llamada: en el mostrador o por otro camino.
    without_call: i64,
    /// De las citas que caían esta semana, cuántas vinieron.
    attended: i64,
    missed: i64,
    cancelled: i64,
    /// Ya pasó la hora y nadie marcó si vino.
    unmarked: i64,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct PersonLine {
    name: String,
    /// Llamadas que contestó.
    answered: i64,
    /// Lo que duraron esas llamadas.
    seconds: i64,
    /// Llamadas que hizo.
    outbound: i64,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct Totals {
    /// Llamadas recibidas.
    calls: i64,
    answered: i64,
    /// Perdidas, al buzón, comunicando o fallidas.
    lost: i64,
    /// De las perdidas, quienes colgaron sin dejar mensaje.
    abandoned: i64,
    /// Personas que llamaban por primera vez a esta clínica.
    first_time: i64,
    outbound: i64,
    texts: i64,
    requested: i64,
    booked: i64,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Figures {
    #[serde(flatten)]
    totals: Totals,
    sources: Vec<SourceLine>,
    people: Vec<PersonLine>,
    /// Vacío: la clínica no usa la agenda.
    appointments: Option<AgendaTotals>,
}

/// Lo que pasó en una clínica en la semana que empieza ese lunes. Si de esa semana ya se borró algo por
/// su plazo, valen las cifras que se guardaron antes.
async fn figures(
    tx: &mut PgConnection,
    location_id: Uuid,
    monday: NaiveDate,
) -> sqlx::Result<Figures> {
    let kept: Option<Jsonb<Figures>> = sqlx::query_scalar(
        "SELECT figures FROM weekly_figures WHERE location_id = $1 AND week_start = $2",
    )
    .bind(location_id)
    .bind(monday)
    .fetch_optional(&mut *tx)
    .await?;
    match kept {
        Some(Jsonb(figures)) => Ok(figures),
        None => count(tx, location_id, monday).await,
    }
}

/// Guarda las cifras de una semana antes de borrar algo de ella. La primera vez es la que vale.
pub async fn keep(tx: &mut PgConnection, location_id: Uuid, monday: NaiveDate) -> sqlx::Result<()> {
    let figures = figures(tx, location_id, monday).await?;
    sqlx::query(
        "INSERT INTO weekly_figures (location_id, week_start, figures) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
    )
    .bind(location_id)
    .bind(monday)
    .bind(Jsonb(figures))
    .execute(tx)
    .await?;
    Ok(())
}

/// Cuenta la semana con lo que hay en la base de datos, en la hora de la clínica.
async fn count(
    tx: &mut PgConnection,
    location_id: Uuid,
    monday: NaiveDate,
) -> sqlx::Result<Figures> {
    let totals = sqlx::query_as(
        "WITH w AS (SELECT $2::date::timestamp AT TIME ZONE 'America/Chicago' AS a,
                           ($2::date + 7)::timestamp AT TIME ZONE 'America/Chicago' AS b),
              mine AS (SELECT k.id, k.outcome, k.contact_id FROM calls k, w
                       WHERE k.location_id = $1 AND k.started_at >= w.a AND k.started_at < w.b)
         SELECT (SELECT count(*) FROM mine) AS calls,
                (SELECT count(*) FROM mine WHERE outcome = 'answered') AS answered,
                (SELECT count(*) FROM mine
                  WHERE outcome IN ('missed', 'voicemail', 'busy', 'failed')) AS lost,
                (SELECT count(*) FROM mine WHERE outcome = 'missed') AS abandoned,
                (SELECT count(DISTINCT mine.contact_id) FROM mine, w
                  WHERE NOT EXISTS (SELECT 1 FROM calls old
                                    WHERE old.location_id = $1 AND old.contact_id = mine.contact_id
                                      AND old.started_at < w.a)
                    -- Llamó antes, aunque esa llamada ya se borrara por su plazo.
                    AND NOT EXISTS (SELECT 1 FROM contacts c
                                    WHERE c.id = mine.contact_id AND c.first_called_on < $2)) AS first_time,
                (SELECT count(*) FROM outbound_calls o, w
                  WHERE o.location_id = $1 AND o.started_at >= w.a AND o.started_at < w.b) AS outbound,
                (SELECT count(*) FROM messages m, w
                  -- Los que salen solos no son conversación: no cuentan.
                  WHERE m.location_id = $1 AND NOT m.automatic AND m.at >= w.a AND m.at < w.b) AS texts,
                (SELECT count(*) FROM call_tags g JOIN mine ON mine.id = g.call_id
                  WHERE g.tag = 'appointment_requested') AS requested,
                (SELECT count(*) FROM call_tags g JOIN mine ON mine.id = g.call_id
                  WHERE g.tag = 'appointment_booked') AS booked",
    )
    .bind(location_id)
    .bind(monday)
    .fetch_one(&mut *tx)
    .await?;
    let sources = sqlx::query_as(
        "SELECT s.source, count(*) AS calls,
                count(*) FILTER (WHERE k.outcome IN ('missed', 'voicemail', 'busy', 'failed')) AS lost,
                count(*) FILTER (WHERE EXISTS (
                    SELECT 1 FROM call_tags g WHERE g.call_id = k.id AND g.tag = 'appointment_booked')) AS booked
         FROM calls k LEFT JOIN call_sources s ON s.call_id = k.id
         WHERE k.location_id = $1
           AND k.started_at >= $2::date::timestamp AT TIME ZONE 'America/Chicago'
           AND k.started_at < ($2::date + 7)::timestamp AT TIME ZONE 'America/Chicago'
         GROUP BY s.source ORDER BY s.source IS NULL, calls DESC, s.source",
    )
    .bind(location_id)
    .bind(monday)
    .fetch_all(&mut *tx)
    .await?;
    let people = sqlx::query_as(
        "WITH w AS (SELECT $2::date::timestamp AT TIME ZONE 'America/Chicago' AS a,
                           ($2::date + 7)::timestamp AT TIME ZONE 'America/Chicago' AS b),
              inbound AS (
                  SELECT a.user_id, count(*) AS answered,
                         COALESCE(sum(EXTRACT(epoch FROM k.ended_at - k.started_at)), 0)::bigint AS seconds
                  -- Quien contesta dos tramos de una llamada la atendió una vez.
                  FROM (SELECT DISTINCT call_id, user_id FROM call_answers) a
                  JOIN calls k ON k.id = a.call_id, w
                  WHERE k.location_id = $1 AND k.started_at >= w.a AND k.started_at < w.b
                  GROUP BY a.user_id),
              made AS (
                  SELECT o.user_id, count(*) AS outbound FROM outbound_calls o, w
                  WHERE o.location_id = $1 AND o.user_id IS NOT NULL
                    AND o.started_at >= w.a AND o.started_at < w.b
                  GROUP BY o.user_id)
         SELECT u.name, COALESCE(i.answered, 0) AS answered, COALESCE(i.seconds, 0) AS seconds,
                COALESCE(m.outbound, 0) AS outbound
         FROM users u
         LEFT JOIN inbound i ON i.user_id = u.id
         LEFT JOIN made m ON m.user_id = u.id
         WHERE i.user_id IS NOT NULL OR m.user_id IS NOT NULL
         ORDER BY answered DESC, outbound DESC, u.name",
    )
    .bind(location_id)
    .bind(monday)
    .fetch_all(&mut *tx)
    .await?;
    let now = clock::now(tx).await?;
    let appointments = sqlx::query_as(
        "WITH w AS (SELECT $2::date::timestamp AT TIME ZONE 'America/Chicago' AS a,
                           ($2::date + 7)::timestamp AT TIME ZONE 'America/Chicago' AS b)
         SELECT count(*) FILTER (WHERE x.booked_at >= w.a AND x.booked_at < w.b AND (x.call_id IS NOT NULL OR x.call_deleted)) AS from_calls,
                count(*) FILTER (WHERE x.booked_at >= w.a AND x.booked_at < w.b AND x.call_id IS NULL AND NOT x.call_deleted) AS without_call,
                count(*) FILTER (WHERE x.starts_at >= w.a AND x.starts_at < w.b AND x.status = 'attended') AS attended,
                count(*) FILTER (WHERE x.starts_at >= w.a AND x.starts_at < w.b AND x.status = 'missed') AS missed,
                count(*) FILTER (WHERE x.starts_at >= w.a AND x.starts_at < w.b AND x.status = 'cancelled') AS cancelled,
                count(*) FILTER (WHERE x.starts_at >= w.a AND x.starts_at < w.b AND x.status = 'booked'
                                   AND x.starts_at < $3) AS unmarked
         FROM w LEFT JOIN appointments x ON x.location_id = $1
         WHERE EXISTS (SELECT 1 FROM location_modules m WHERE m.location_id = $1 AND m.module = 'appointments')
         GROUP BY w.a, w.b",
    )
    .bind(location_id)
    .bind(monday)
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(Figures {
        totals,
        sources,
        people,
        appointments,
    })
}

/// El lunes de la semana en curso, en la hora de las clínicas.
async fn this_week(tx: &mut PgConnection) -> sqlx::Result<NaiveDate> {
    let now = clock::now(tx).await?;
    sqlx::query_scalar("SELECT date_trunc('week', $1 AT TIME ZONE 'America/Chicago')::date")
        .bind(now)
        .fetch_one(tx)
        .await
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Asked {
    /// Sin clínica: la primera de las suyas.
    location_id: Option<Uuid>,
    /// El lunes de la semana. Sin fecha: la semana en curso.
    week: Option<NaiveDate>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ReportClinic {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Report {
    clinics: Vec<ReportClinic>,
    location_id: Uuid,
    /// El lunes de la semana que se enseña.
    week: NaiveDate,
    /// El lunes de la semana en curso: más allá no hay nada.
    current_week: NaiveDate,
    #[serde(flatten)]
    figures: Figures,
}

/// El informe de una semana. Lo ven dirección, supervisión y marketing, cada cual de sus clínicas.
#[utoipa::path(get, path = "/api/reports/weekly", params(Asked), responses(
    (status = OK, body = Report),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn weekly(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Query(asked): Query<Asked>,
) -> Result<Json<Report>, AppError> {
    let mut scope = Scope::of(&user.grants, Permission::ManageClinic);
    let campaigns = Scope::of(&user.grants, Permission::SeeCampaigns);
    scope.organizations.extend(campaigns.organizations);
    scope.locations.extend(campaigns.locations);
    if scope.organizations.is_empty() {
        return Err(AppError::Forbidden);
    }
    let mut tx = pool.begin().await?;
    let clinics: Vec<ReportClinic> = sqlx::query_as(
        "SELECT l.id, l.name FROM locations l
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY l.organization_id, l.id",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&mut *tx)
    .await?;
    let location_id = match asked.location_id {
        Some(id) if clinics.iter().any(|clinic| clinic.id == id) => id,
        Some(_) => return Err(AppError::NotFound),
        None => clinics.first().ok_or(AppError::NotFound)?.id,
    };
    let current_week = this_week(&mut tx).await?;
    let week = asked.week.unwrap_or(current_week);
    if week.weekday() != Weekday::Mon || week > current_week {
        return Err(AppError::Invalid(
            "la semana empieza en lunes y no puede ser futura",
        ));
    }
    let figures = figures(&mut tx, location_id, week).await?;
    Ok(Json(Report {
        clinics,
        location_id,
        week,
        current_week,
        figures,
    }))
}

fn duration(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// Un día como se lee en la aplicación: «7 dic 2026» o «Dec 7, 2026».
pub(crate) fn day_text(day: NaiveDate, english: bool) -> String {
    const ENGLISH: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const SPANISH: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ];
    let month = day.month0() as usize;
    if english {
        format!("{} {}, {}", ENGLISH[month], day.day(), day.year())
    } else {
        format!("{} {} {}", day.day(), SPANISH[month], day.year())
    }
}

/// El correo de la semana, en el idioma de la empresa. Solo totales. Los avisos por accesos fuera
/// de lo normal van contados, sin decir de quién.
fn email(
    english: bool,
    location: &str,
    monday: NaiveDate,
    figures: &Figures,
    alerts: i64,
) -> (String, String) {
    let sunday = monday + Days::new(6);
    let Totals {
        calls,
        answered,
        lost,
        abandoned,
        first_time,
        outbound,
        texts,
        requested,
        booked,
    } = figures.totals;
    let source = |source: Option<Source>| match (source, english) {
        (Some(Source::GoogleAds), true) => "Google ads",
        (Some(Source::GoogleAds), false) => "Anuncios de Google",
        (Some(Source::GoogleProfile), true) => "Google profile",
        (Some(Source::GoogleProfile), false) => "Ficha de Google",
        (Some(Source::Website), true) => "Clinic website",
        (Some(Source::Website), false) => "Web de la clínica",
        (Some(Source::LocationExtension), true) => "Location extension",
        (Some(Source::LocationExtension), false) => "Extensión de ubicación",
        (Some(Source::Facebook), _) => "Facebook",
        (None, true) => "Other numbers",
        (None, false) => "Otros números",
    };
    let mut lines = if english {
        vec![
            format!(
                "Week of {} to {}",
                day_text(monday, true),
                day_text(sunday, true)
            ),
            String::new(),
            format!("Calls received: {calls} (answered {answered}, lost {lost})"),
            format!("Hung up without leaving a message: {abandoned}"),
            format!("First-time callers: {first_time}"),
            format!("Calls made: {outbound}"),
            format!("Text messages: {texts}"),
            format!("Appointments requested: {requested}. Booked: {booked}"),
        ]
    } else {
        vec![
            format!(
                "Semana del {} al {}",
                day_text(monday, false),
                day_text(sunday, false)
            ),
            String::new(),
            format!("Llamadas recibidas: {calls} (contestadas {answered}, perdidas {lost})"),
            format!("Colgaron sin dejar mensaje: {abandoned}"),
            format!("Personas que llamaban por primera vez: {first_time}"),
            format!("Llamadas hechas: {outbound}"),
            format!("Mensajes de texto: {texts}"),
            format!("Citas pedidas: {requested}. Agendadas: {booked}"),
        ]
    };
    if !figures.sources.is_empty() {
        lines.push(String::new());
        lines.push(
            if english {
                "Where calls came from:"
            } else {
                "De dónde vinieron las llamadas:"
            }
            .into(),
        );
        for line in &figures.sources {
            let booked = match (line.booked, english) {
                (0, _) => String::new(),
                (booked, true) => format!(" ({booked} booked)"),
                (booked, false) => format!(" ({booked} con cita)"),
            };
            lines.push(format!("- {}: {}{booked}", source(line.source), line.calls));
        }
    }
    if let Some(AgendaTotals {
        from_calls,
        without_call,
        attended,
        missed,
        cancelled,
        unmarked,
    }) = figures.appointments
    {
        lines.push(String::new());
        if english {
            lines.push(format!(
                "Appointments booked this week: {from_calls} from calls, {without_call} without a call"
            ));
            lines.push(format!(
                "This week's appointments: {attended} came, {missed} did not come, {cancelled} cancelled, {unmarked} not marked yet"
            ));
        } else {
            lines.push(format!(
                "Citas agendadas esta semana: {from_calls} desde llamadas, {without_call} sin llamada"
            ));
            lines.push(format!(
                "Citas de esta semana: vinieron {attended}, no vinieron {missed}, canceladas {cancelled}, sin marcar {unmarked}"
            ));
        }
    }
    if !figures.people.is_empty() {
        lines.push(String::new());
        lines.push(
            if english {
                "By person:"
            } else {
                "Por persona:"
            }
            .into(),
        );
        for person in &figures.people {
            lines.push(if english {
                format!(
                    "- {}: answered {} ({}), made {}",
                    person.name,
                    person.answered,
                    duration(person.seconds),
                    person.outbound
                )
            } else {
                format!(
                    "- {}: contestó {} ({}), hizo {}",
                    person.name,
                    person.answered,
                    duration(person.seconds),
                    person.outbound
                )
            });
        }
    }
    lines.push(String::new());
    lines.push(if english {
        format!("Alerts for unusual access: {alerts}")
    } else {
        format!("Avisos por accesos fuera de lo normal: {alerts}")
    });
    let subject = if english {
        format!("Weekly report for {location}")
    } else {
        format!("Informe semanal de {location}")
    };
    (subject, lines.join("\n"))
}

#[derive(sqlx::FromRow)]
struct Due {
    id: Uuid,
    organization_id: Uuid,
    name: String,
    report_email: String,
    default_locale: String,
}

async fn queue(tx: &mut PgConnection, clinic: &Due, monday: NaiveDate) -> sqlx::Result<()> {
    let figures = figures(tx, clinic.id, monday).await?;
    let english = clinic.default_locale == "en";
    // Los de esta clínica. Los de una cuenta de toda la empresa llegan solo a dirección.
    let alerts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM access_alerts
         WHERE $1 = ANY (location_ids) AND day >= $2 AND day < $2 + 7",
    )
    .bind(clinic.id)
    .bind(monday)
    .fetch_one(&mut *tx)
    .await?;
    let (subject, body) = email(english, &clinic.name, monday, &figures, alerts);
    mail::queue(
        tx,
        clinic.organization_id,
        &clinic.report_email,
        &subject,
        &body,
    )
    .await
}

/// Deja en la cola el informe de la última semana completa de cada clínica que lo pide y todavía
/// no lo tiene. Devuelve cuántos. Llamarlo de más no envía nada dos veces.
pub async fn send_due(pool: &PgPool) -> sqlx::Result<usize> {
    let mut tx = pool.begin().await?;
    let last_week = this_week(&mut tx).await? - Days::new(7);
    // Dos copias de la aplicación no preparan el mismo informe.
    let due: Vec<Due> = sqlx::query_as(
        "SELECT l.id, l.organization_id, l.name, l.report_email, o.default_locale
         FROM locations l JOIN organizations o ON o.id = l.organization_id
         WHERE l.report_email IS NOT NULL AND NOT EXISTS (
             SELECT 1 FROM weekly_reports r WHERE r.location_id = l.id AND r.week_start = $1)
         ORDER BY l.organization_id, l.id FOR UPDATE OF l SKIP LOCKED",
    )
    .bind(last_week)
    .fetch_all(&mut *tx)
    .await?;
    for clinic in &due {
        queue(&mut tx, clinic, last_week).await?;
        sqlx::query("INSERT INTO weekly_reports (location_id, week_start) VALUES ($1, $2)")
            .bind(clinic.id)
            .bind(last_week)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(due.len())
}

/// Cada cuánto se mira si ya es lunes.
const CHECK: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Prepara los informes cuando toca, sin parar.
pub async fn follow(pool: PgPool) {
    loop {
        if let Err(error) = send_due(&pool).await {
            tracing::warn!(?error, "no se pudieron preparar los informes semanales");
        }
        tokio::time::sleep(CHECK).await;
    }
}

/// Al pedir el informe por primera vez no llega el de una semana en la que nadie lo esperaba:
/// el primero es el del lunes siguiente.
pub async fn start_from_now(tx: &mut PgConnection, location_id: Uuid) -> sqlx::Result<()> {
    let last_week = this_week(tx).await? - Days::new(7);
    sqlx::query(
        "INSERT INTO weekly_reports (location_id, week_start) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(location_id)
    .bind(last_week)
    .execute(tx)
    .await?;
    Ok(())
}

/// En la demo, el informe de lo que va de semana sale al momento, sin esperar al lunes.
#[utoipa::path(post, path = "/api/demo/report", responses(
    (status = NO_CONTENT),
    (status = NOT_FOUND, body = ErrorBody),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
pub async fn demo_send(State(pool): State<PgPool>) -> Result<StatusCode, AppError> {
    let mut tx = pool.begin().await?;
    let clinic: Option<Due> = sqlx::query_as(
        "SELECT l.id, l.organization_id, l.name, l.report_email, o.default_locale
         FROM locations l JOIN organizations o ON o.id = l.organization_id
         WHERE o.is_demo AND l.report_email IS NOT NULL ORDER BY l.organization_id, l.id LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let clinic = clinic.ok_or(AppError::NotFound)?;
    let monday = this_week(&mut tx).await?;
    queue(&mut tx, &clinic, monday).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn week() -> Figures {
        Figures {
            totals: Totals {
                calls: 144,
                answered: 120,
                lost: 24,
                abandoned: 9,
                first_time: 31,
                outbound: 56,
                texts: 165,
                requested: 12,
                booked: 9,
            },
            sources: vec![
                SourceLine {
                    source: Some(Source::GoogleProfile),
                    calls: 90,
                    lost: 10,
                    booked: 3,
                },
                SourceLine {
                    source: None,
                    calls: 54,
                    lost: 14,
                    booked: 0,
                },
            ],
            people: vec![PersonLine {
                name: "Lucía Ferrer".into(),
                answered: 80,
                seconds: 12_010,
                outbound: 30,
            }],
            appointments: Some(AgendaTotals {
                from_calls: 9,
                without_call: 4,
                attended: 10,
                missed: 2,
                cancelled: 1,
                unmarked: 1,
            }),
        }
    }

    #[test]
    fn el_correo_cuenta_la_semana_en_el_idioma_de_la_empresa() {
        let monday = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let (subject, body) = email(false, "Clínica Jacaranda", monday, &week(), 2);
        assert_eq!(subject, "Informe semanal de Clínica Jacaranda");
        assert_eq!(
            body,
            "Semana del 7 dic 2026 al 13 dic 2026\n\n\
             Llamadas recibidas: 144 (contestadas 120, perdidas 24)\n\
             Colgaron sin dejar mensaje: 9\n\
             Personas que llamaban por primera vez: 31\n\
             Llamadas hechas: 56\n\
             Mensajes de texto: 165\n\
             Citas pedidas: 12. Agendadas: 9\n\n\
             De dónde vinieron las llamadas:\n\
             - Ficha de Google: 90 (3 con cita)\n\
             - Otros números: 54\n\n\
             Citas agendadas esta semana: 9 desde llamadas, 4 sin llamada\n\
             Citas de esta semana: vinieron 10, no vinieron 2, canceladas 1, sin marcar 1\n\n\
             Por persona:\n\
             - Lucía Ferrer: contestó 80 (3 h 20 min), hizo 30\n\n\
             Avisos por accesos fuera de lo normal: 2"
        );
        let (subject, body) = email(true, "Clínica Jacaranda", monday, &week(), 0);
        assert_eq!(subject, "Weekly report for Clínica Jacaranda");
        assert!(body.starts_with("Week of Dec 7, 2026 to Dec 13, 2026\n\nCalls received: 144"));
        assert!(body.ends_with(
            "- Lucía Ferrer: answered 80 (3 h 20 min), made 30\n\nAlerts for unusual access: 0"
        ));
    }

    #[test]
    fn una_semana_sin_nada_no_inventa_apartados() {
        let monday = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let (_, body) = email(false, "Clínica Jacaranda", monday, &Figures::default(), 0);
        assert!(body.ends_with(
            "Citas pedidas: 0. Agendadas: 0\n\nAvisos por accesos fuera de lo normal: 0"
        ));
        assert_eq!(
            (duration(29), duration(90), duration(3_600)),
            ("0 min".into(), "2 min".into(), "1 h 0 min".into())
        );
    }
}
