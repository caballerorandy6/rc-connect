//! Guarda los eventos de las llamadas y las muestra según el alcance de cada persona.

use anyhow::Context;
use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Permission, Scope, manages},
    audit,
    auth::CurrentUser,
    calls::{Event, EventKind, Outcome, Summary, summarize},
    clock,
    error::{AppError, ErrorBody},
    inbox, missed,
    routes::AppState,
    simulator::Scenario,
    tasks::Refusal,
    tracking,
};

const MAX_REASON: usize = 500;

/// A quién pertenece una llamada. Va con cada evento porque el primero en llegar puede ser cualquiera.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct CallRef {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub location_id: Uuid,
    pub contact_id: Option<Uuid>,
}

/// Guarda un evento y recalcula la llamada. Repetirlo no cambia nada.
pub async fn record(
    tx: &mut PgConnection,
    call: &CallRef,
    event: &Event,
) -> anyhow::Result<Summary> {
    sqlx::query(
        "INSERT INTO calls (id, organization_id, location_id, contact_id, started_at)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (id) DO NOTHING",
    )
    .bind(call.id)
    .bind(call.organization_id)
    .bind(call.location_id)
    .bind(call.contact_id)
    .bind(event.at)
    .execute(&mut *tx)
    .await?;
    // Los eventos simultáneos de una misma llamada se procesan uno detrás de otro.
    sqlx::query(
        "SELECT id FROM calls WHERE id = $1 AND organization_id = $2 AND location_id = $3 FOR UPDATE",
    )
    .bind(call.id)
    .bind(call.organization_id)
    .bind(call.location_id)
    .fetch_optional(&mut *tx)
    .await?
    .context("la llamada ya existe en otra sede")?;
    sqlx::query(
        "INSERT INTO call_events (call_id, key, sequence, at, detail)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (call_id, key) DO NOTHING",
    )
    .bind(call.id)
    .bind(&event.key)
    .bind(event.sequence)
    .bind(event.at)
    .bind(sqlx::types::Json(&event.kind))
    .execute(&mut *tx)
    .await?;

    let summary = summarize(&load_events(tx, call.id).await?);
    sqlx::query(
        "UPDATE calls SET ended_at = $2, outcome = $3, original_outcome = $4, legs = $5, after_hours = $6, topic = $7,
             started_at = (SELECT min(at) FROM call_events WHERE call_id = $1)
         WHERE id = $1",
    )
    .bind(call.id)
    .bind(summary.ended_at)
    .bind(summary.outcome)
    .bind(summary.original_outcome)
    .bind(summary.legs)
    .bind(summary.after_hours)
    .bind(summary.topic)
    .execute(&mut *tx)
    .await?;
    inbox::sync(tx, call, &summary, event.at).await?;
    Ok(summary)
}

async fn load_events(connection: &mut PgConnection, call_id: Uuid) -> sqlx::Result<Vec<Event>> {
    let rows: Vec<(String, i32, DateTime<Utc>, sqlx::types::Json<EventKind>)> = sqlx::query_as(
        "SELECT key, sequence, at, detail FROM call_events WHERE call_id = $1 ORDER BY at, sequence",
    )
    .bind(call_id)
    .fetch_all(connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(key, sequence, at, kind)| Event {
            key,
            sequence,
            at,
            kind: kind.0,
        })
        .collect())
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Call {
    id: Uuid,
    location_id: Uuid,
    location: String,
    contact_id: Option<Uuid>,
    /// Sin nombre: no se sabe quién llamó.
    contact: Option<String>,
    /// La clínica usa la agenda de citas.
    agenda: bool,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    outcome: Outcome,
    original_outcome: Outcome,
    legs: i16,
    /// El número que se marcó al principio. Vacío en las llamadas simuladas.
    dialed: Option<String>,
    /// Quién contestó, en orden. Vacío si no contestó nadie o no se sabe quién.
    answered_by: Vec<String>,
    /// Hay grabación y esta persona puede escucharla.
    recorded: bool,
    /// Si pidió cita y si quedó agendada.
    #[schema(value_type = Vec<crate::reports::Tag>)]
    tags: Vec<String>,
}

async fn find_calls(
    pool: &PgPool,
    user: &CurrentUser,
    id: Option<Uuid>,
) -> Result<Vec<Call>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let audible = Scope::of(&user.grants, Permission::HearRecordings);
    Ok(sqlx::query_as(
        "SELECT k.id, k.location_id, l.name AS location, k.contact_id, c.name AS contact, k.started_at, k.ended_at,
                EXISTS (SELECT 1 FROM location_modules x
                        WHERE x.location_id = k.location_id AND x.module = 'appointments') AS agenda,
                k.outcome, k.original_outcome, k.legs, v.dialed,
                ARRAY(SELECT u.name FROM call_answers a JOIN users u ON u.id = a.user_id
                      WHERE a.call_id = k.id ORDER BY a.leg) AS answered_by,
                COALESCE(v.has_recording, false) AND EXISTS (
                    SELECT 1 FROM unnest($4::uuid[], $5::uuid[]) AS s (organization_id, location_id)
                    WHERE s.organization_id = k.organization_id
                      AND (s.location_id IS NULL OR s.location_id = k.location_id)) AS recorded,
                ARRAY(SELECT g.tag FROM call_tags g WHERE g.call_id = k.id ORDER BY g.tag DESC) AS tags
         FROM calls k
         JOIN locations l ON l.id = k.location_id
         LEFT JOIN contacts c ON c.id = k.contact_id
         LEFT JOIN voice_calls v ON v.call_id = k.id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = k.organization_id
               AND (s.location_id IS NULL OR s.location_id = k.location_id))
           AND ($3::uuid IS NULL OR k.id = $3)
         ORDER BY k.started_at DESC, k.id DESC LIMIT 200",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .bind(id)
    .bind(audible.organizations)
    .bind(audible.locations)
    .fetch_all(pool)
    .await?)
}

#[utoipa::path(get, path = "/api/calls", responses(
    (status = OK, body = Vec<Call>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn calls(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Call>>, AppError> {
    let found = find_calls(&pool, &user, None).await?;
    let organizations = user.scope(Permission::SeeContacts)?.organizations;
    let mut connection = pool.acquire().await?;
    audit::listed(&mut connection, user.id, &organizations, audit::List::Calls).await?;
    Ok(Json(found))
}

#[derive(Serialize, ToSchema)]
pub struct CallDetail {
    #[serde(flatten)]
    call: Call,
    events: Vec<Event>,
    /// Quién contestó cada tramo, si se sabe.
    answers: Vec<CallAnswer>,
    campaign: Option<String>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct CallAnswer {
    leg: i16,
    person: String,
}

#[utoipa::path(get, path = "/api/calls/{id}", params(("id" = Uuid, Path)), responses(
    (status = OK, body = CallDetail),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn call(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<CallDetail>, AppError> {
    let call = find_calls(&pool, &user, Some(id)).await?.pop();
    let call = call.ok_or(AppError::NotFound)?;
    let mut connection = pool.acquire().await?;
    let events = load_events(&mut connection, id).await?;
    let answers = sqlx::query_as(
        "SELECT a.leg, u.name AS person FROM call_answers a JOIN users u ON u.id = a.user_id
         WHERE a.call_id = $1 ORDER BY a.leg",
    )
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    let campaign = sqlx::query_scalar(
        "SELECT c.campaign FROM calls k LEFT JOIN contacts c ON c.id = k.contact_id WHERE k.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await?;
    Ok(Json(CallDetail {
        call,
        events,
        answers,
        campaign,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct Correction {
    outcome: Outcome,
    #[schema(min_length = 1, max_length = 500)]
    reason: String,
}

#[utoipa::path(post, path = "/api/calls/{id}/corrections", params(("id" = Uuid, Path)),
    request_body = Correction, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn correct(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Correction>,
) -> Result<axum::http::StatusCode, AppError> {
    let reason = body.reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON {
        return Err(AppError::Invalid(
            "escribe un motivo de hasta 500 caracteres",
        ));
    }
    if body.outcome == Outcome::InProgress {
        return Err(AppError::Invalid("elige un resultado definitivo"));
    }
    user.scope(Permission::SeeContacts)?;

    let mut tx = pool.begin().await?;
    let (organization_id, location_id, contact_id, ended): (Uuid, Uuid, Option<Uuid>, bool) =
        sqlx::query_as(
            "SELECT organization_id, location_id, contact_id, ended_at IS NOT NULL
             FROM calls WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;
    let roles = user.roles_with(Permission::SeeContacts, organization_id, location_id);
    if roles.is_empty() {
        return Err(AppError::NotFound);
    }
    if !ended {
        return Err(AppError::Invalid("la llamada no ha terminado"));
    }
    inbox::lock_person(&mut tx, id).await?;
    // La corrección puede cerrar la tarea: no se hace a espaldas de quien la tiene.
    let assignee: Option<Uuid> = sqlx::query_scalar(
        "SELECT assignee_id FROM tasks WHERE call_id = $1 AND status = 'open' FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    if assignee.is_some_and(|person| person != user.id) && !manages(&roles) {
        return Err(Refusal::Taken.into());
    }
    let sequence: i32 = sqlx::query_scalar(
        "SELECT COALESCE(max(sequence), 0) + 1 FROM call_events WHERE call_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let event = Event {
        key: format!("correction-{sequence}"),
        sequence,
        at: clock::now(&mut tx).await?,
        kind: EventKind::Corrected {
            outcome: body.outcome,
            reason: reason.to_owned(),
            by: user.id,
        },
    };
    let call = CallRef {
        id,
        organization_id,
        location_id,
        contact_id,
    };
    record(&mut tx, &call, &event).await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct Simulation {
    scenario: Scenario,
    /// El número de origen que marcó, si llamó a uno. La llamada entra en la clínica de ese número.
    #[serde(default)]
    number: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct Simulated {
    id: Uuid,
    contact: String,
    location: String,
    outcome: Outcome,
}

/// Simula una llamada en la primera sede de la demo, o en la del número de origen que se marque,
/// y mueve el reloj hasta que termina.
#[utoipa::path(post, path = "/api/demo/calls", request_body = Simulation, responses(
    (status = OK, body = Simulated),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
pub async fn simulate(
    State(state): State<AppState>,
    Json(body): Json<Simulation>,
) -> Result<Json<Simulated>, AppError> {
    let pool = &state.pool;
    let mut tx = pool.begin().await?;
    // El reloj hace de turno: dos simulaciones a la vez no comparten hora ni número.
    let start: DateTime<Utc> = sqlx::query_scalar("SELECT now FROM demo_clock FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    let number: i64 = sqlx::query_scalar("SELECT count(*) FROM calls")
        .fetch_one(&mut *tx)
        .await?;
    let (organization_id, location_id, contact_id, contact, location): (
        Uuid,
        Uuid,
        Uuid,
        String,
        String,
    ) = sqlx::query_as(
        "WITH people AS (
             SELECT c.organization_id, c.location_id, c.id, c.name, l.name AS location,
                    row_number() OVER (ORDER BY c.id) - 1 AS position, count(*) OVER () AS total
             FROM contacts c JOIN locations l ON l.id = c.location_id
             WHERE c.location_id = CASE WHEN $2::text IS NULL THEN (
                 SELECT l.id FROM locations l JOIN organizations o ON o.id = l.organization_id
                 WHERE o.is_demo ORDER BY l.organization_id, l.id LIMIT 1)
                 ELSE (SELECT location_id FROM tracking_numbers WHERE number = $2) END)
         SELECT organization_id, location_id, id, name, location
         FROM people WHERE position = $1 % total",
    )
    .bind(number)
    .bind(&body.number)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::Invalid("ese número no es de ninguna clínica"))?;
    let call = CallRef {
        id: Uuid::from_u128((0xCA11 << 64) + number as u128 + 1),
        organization_id,
        location_id,
        contact_id: Some(contact_id),
    };
    let (outcome, end) = play(&mut tx, &call, body.scenario, start).await?;
    if let Some(dialed) = &body.number {
        tracking::attribute(&mut tx, call.id, dialed, None, start).await?;
    }
    sqlx::query("UPDATE demo_clock SET now = $1")
        .bind(end)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // La llamada ya está guardada: si el aviso falla, se vuelve a intentar con la siguiente.
    if let Err(error) = tracking::report_pending(pool, state.ads).await {
        tracing::warn!(?error, "no se pudo avisar a Google Ads");
    }
    text_missed(&state).await;
    Ok(Json(Simulated {
        id: call.id,
        contact,
        location,
        outcome,
    }))
}

/// En la demo el mensaje automático sale en el acto, sin esperar al repaso.
async fn text_missed(state: &AppState) {
    if let Err(error) = missed::send_due(&state.pool, &state.sms).await {
        tracing::warn!(?error, "no se pudo mirar si hay llamadas perdidas nuevas");
    }
}

/// Guarda todos los eventos de una llamada simulada; devuelve cómo y cuándo termina.
async fn play(
    tx: &mut PgConnection,
    call: &CallRef,
    scenario: Scenario,
    start: DateTime<Utc>,
) -> anyhow::Result<(Outcome, DateTime<Utc>)> {
    let mut result = (Outcome::InProgress, start);
    for event in scenario.events(start) {
        result = (record(tx, call, &event).await?.outcome, event.at);
    }
    Ok(result)
}

const MORNING: TimeDelta = TimeDelta::hours(3);

/// Una llamada de cada contacto de la red de clínicas, repartidas en tres horas.
#[utoipa::path(post, path = "/api/demo/morning", responses(
    (status = NO_CONTENT),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
pub async fn simulate_morning(
    State(state): State<AppState>,
) -> Result<axum::http::StatusCode, AppError> {
    const MIX: [Scenario; 10] = [
        Scenario::Answered,
        Scenario::NoAnswer,
        Scenario::Answered,
        Scenario::Forwarded,
        Scenario::Voicemail,
        Scenario::Answered,
        Scenario::Busy,
        Scenario::Answered,
        Scenario::PhoneSystem,
        Scenario::Answered,
    ];
    let mut tx = state.pool.begin().await?;
    let start: DateTime<Utc> = sqlx::query_scalar("SELECT now FROM demo_clock FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM calls")
        .fetch_one(&mut *tx)
        .await?;
    let people: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT organization_id, location_id, id FROM contacts
         WHERE organization_id = (SELECT id FROM organizations WHERE is_demo ORDER BY id LIMIT 1)
         ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let gap = MORNING / (people.len() as i32 + 1);
    for (index, (organization_id, location_id, contact_id)) in people.into_iter().enumerate() {
        let call = CallRef {
            id: Uuid::from_u128((0xCA11 << 64) + made as u128 + index as u128 + 1),
            organization_id,
            location_id,
            contact_id: Some(contact_id),
        };
        let at = start + gap * index as i32;
        play(&mut tx, &call, MIX[index % MIX.len()], at).await?;
    }
    sqlx::query("UPDATE demo_clock SET now = $1")
        .bind(start + MORNING)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    text_missed(&state).await;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
