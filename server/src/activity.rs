//! Qué pasó en cada clínica y quién lo hizo, junto y en orden. Solo se consulta.

use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Json as Jsonb};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{Permission, Scope},
    audit::List,
    auth::CurrentUser,
    calls::Outcome,
    error::{AppError, ErrorBody},
    inbox::TaskChange,
    settings::Changed,
};

const MAX_ENTRIES: usize = 200;

#[derive(Clone, Copy, Debug, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum ActivityKind {
    Call,
    Task,
    Correction,
    Message,
    Listen,
    Settings,
    View,
    SignIn,
    Rejected,
    List,
    Cost,
    Import,
}

/// Sin el contenido de los mensajes ni de las notas: solo que los hubo.
#[derive(Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    Call {
        call_id: Uuid,
        outcome: Outcome,
        /// Vacío mientras está en curso.
        seconds: Option<i32>,
        answered_by: Vec<String>,
    },
    Task {
        change: TaskChange,
    },
    Correction {
        call_id: Uuid,
        outcome: Outcome,
        reason: String,
    },
    /// Sin persona: lo escribió el paciente.
    Message,
    Listen {
        voicemail: bool,
        allowed: bool,
    },
    Settings {
        changed: Vec<Changed>,
    },
    /// Vio la ficha o la conversación de un paciente.
    View,
    SignIn,
    /// Contraseña incorrecta en la cuenta de esa persona: no se sabe quién la escribió.
    Rejected,
    /// Consultó una lista entera.
    List {
        list: List,
    },
    /// Cambió la cuota de una clínica.
    Cost,
    /// Importó movimientos.
    Import {
        added: i32,
    },
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ActivityEntry {
    id: String,
    at: DateTime<Utc>,
    /// Quién lo hizo. Vacío si fue el paciente.
    person: Option<String>,
    contact: Option<String>,
    /// Vacío: es de toda la empresa.
    location: Option<String>,
    #[serde(flatten)]
    #[schema(value_type = What)]
    what: Jsonb<What>,
}

/// Una opción de un filtro.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Choice {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Activity {
    /// De lo más reciente a lo más antiguo.
    entries: Vec<ActivityEntry>,
    /// Hay más de las que caben: conviene filtrar.
    more: bool,
    people: Vec<Choice>,
    locations: Vec<Choice>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ActivityFilter {
    #[param(inline)]
    kind: Option<ActivityKind>,
    location: Option<Uuid>,
    person: Option<Uuid>,
    /// Parte del nombre del paciente.
    contact: Option<String>,
}

#[utoipa::path(get, path = "/api/activity", params(ActivityFilter), responses(
    (status = OK, body = Activity),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn activity(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Query(filter): Query<ActivityFilter>,
) -> Result<Json<Activity>, AppError> {
    let scope = user.scope(Permission::ManageClinic)?;
    // Escuchas, entradas y dinero: solo dirección.
    let private = Scope::of(&user.grants, Permission::SeeRecordingLog);
    let mut connection = pool.acquire().await?;
    let mut entries: Vec<ActivityEntry> = sqlx::query_as(
        "SELECT x.id, x.at, u.name AS person, c.name AS contact, l.name AS location, x.what
         FROM (
             SELECT 'call-' || k.id AS id, k.started_at AS at, k.location_id, k.contact_id,
                    NULL::uuid AS user_id, NULL::uuid AS organization_id,
                    jsonb_build_object('kind', 'call', 'call_id', k.id, 'outcome', k.outcome,
                        'seconds', floor(EXTRACT(EPOCH FROM k.ended_at - k.started_at))::int,
                        'answered_by', ARRAY(
                            SELECT u.name FROM call_answers a JOIN users u ON u.id = a.user_id
                            WHERE a.call_id = k.id ORDER BY a.leg)) AS what
             FROM calls k
             UNION ALL
             SELECT 'task-' || e.id, e.at, k.location_id, k.contact_id, e.user_id, NULL,
                    jsonb_build_object('kind', 'task', 'change', e.detail - 'note')
             FROM task_events e JOIN calls k ON k.id = e.call_id WHERE e.user_id IS NOT NULL
             UNION ALL
             SELECT 'correction-' || e.call_id || e.key, e.at, k.location_id, k.contact_id,
                    (e.detail ->> 'by')::uuid, NULL,
                    jsonb_build_object('kind', 'correction', 'call_id', k.id,
                        'outcome', e.detail -> 'outcome', 'reason', e.detail -> 'reason')
             FROM call_events e JOIN calls k ON k.id = e.call_id WHERE e.detail ->> 'kind' = 'corrected'
             UNION ALL
             SELECT 'message-' || m.id, m.at, m.location_id, m.contact_id, m.sent_by, NULL,
                    jsonb_build_object('kind', 'message')
             FROM messages m
             UNION ALL
             SELECT 'listen-' || a.id, a.at, a.location_id, a.contact_id, a.user_id, NULL,
                    jsonb_build_object('kind', 'listen', 'voicemail', a.voicemail, 'allowed', a.allowed)
             FROM recording_access a
             UNION ALL
             SELECT 'settings-' || s.id, s.at, s.location_id, NULL, s.user_id, NULL,
                    jsonb_build_object('kind', 'settings', 'changed', s.changed)
             FROM settings_changes s
             UNION ALL
             SELECT 'access-' || a.id, a.at, a.location_id, a.contact_id, a.user_id, a.organization_id,
                    a.detail || jsonb_build_object('kind', a.kind)
             FROM access_log a
         ) x
         LEFT JOIN locations l ON l.id = x.location_id
         LEFT JOIN contacts c ON c.id = x.contact_id
         LEFT JOIN users u ON u.id = x.user_id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = COALESCE(l.organization_id, x.organization_id)
               AND (s.location_id IS NULL OR s.location_id = l.id))
           AND (x.what ->> 'kind' NOT IN ('listen', 'sign_in', 'rejected', 'list', 'cost', 'import') OR EXISTS (
             SELECT 1 FROM unnest($3::uuid[], $4::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = COALESCE(l.organization_id, x.organization_id)
               AND (s.location_id IS NULL OR s.location_id = l.id)))
           AND ($5::text IS NULL OR x.what ->> 'kind' = $5)
           AND ($6::uuid IS NULL OR l.id = $6)
           AND ($7::uuid IS NULL OR x.user_id = $7 OR EXISTS (
             SELECT 1 FROM call_answers a WHERE a.call_id::text = x.what ->> 'call_id' AND a.user_id = $7))
           AND ($8::text IS NULL OR strpos(lower(c.name), lower($8)) > 0)
         -- En un mismo instante de la demo, la llamada es lo último: el reloj se para al acabar la anterior.
         ORDER BY x.at DESC, x.what ->> 'kind' = 'call' DESC, x.id DESC LIMIT $9",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .bind(private.organizations)
    .bind(private.locations)
    .bind(filter.kind)
    .bind(filter.location)
    .bind(filter.person)
    .bind(filter.contact.as_deref().map(str::trim).filter(|name| !name.is_empty()))
    .bind(MAX_ENTRIES as i64 + 1)
    .fetch_all(&mut *connection)
    .await?;
    let more = entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    let people = sqlx::query_as(
        "SELECT DISTINCT u.id, u.name FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.role <> 'marketing' AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = m.organization_id
               AND (s.location_id IS NULL OR m.location_id IS NULL OR s.location_id = m.location_id))
         ORDER BY u.name",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&mut *connection)
    .await?;
    let locations = sqlx::query_as(
        "SELECT l.id, l.name FROM locations l
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY l.name",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&mut *connection)
    .await?;
    Ok(Json(Activity {
        entries,
        more,
        people,
        locations,
    }))
}
