//! Qué pasó en cada clínica y quién lo hizo, junto y en orden. Solo se consulta.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Json as Jsonb};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{Permission, Scope},
    alerts::Alert,
    appointments::Log,
    audit::{self, AccountChange, List},
    auth::CurrentUser,
    calls::Outcome,
    error::{AppError, ErrorBody},
    fax::FaxStatus,
    inbox::TaskChange,
    reports::Tag,
    retention::Periods,
    settings::Changed,
};

const MAX_ENTRIES: usize = 200;

#[derive(Clone, Copy, Debug, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum ActivityKind {
    Call,
    Outbound,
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
    Account,
    Fax,
    FaxOpen,
    FaxFiled,
    CallTag,
    Appointment,
    Alert,
    Retention,
    Purge,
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
    /// Alguien del equipo llamó desde la aplicación.
    Outbound {
        /// Lo que hablaron. Vacío si no contestaron.
        seconds: Option<i32>,
    },
    Task {
        change: TaskChange,
    },
    Correction {
        call_id: Uuid,
        outcome: Outcome,
        reason: String,
    },
    /// Sin persona: lo escribió el paciente, o salió solo tras una llamada perdida.
    Message {
        #[serde(default)]
        automatic: bool,
    },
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
    /// Creó una cuenta, o cambió permisos o contraseña.
    Account {
        change: AccountChange,
        /// De quién es la cuenta.
        about: String,
    },
    /// Llegó un fax o alguien lo envió. Sin persona: llegó.
    Fax {
        incoming: bool,
        pages: Option<i32>,
        status: FaxStatus,
    },
    /// Abrió el documento de un fax.
    FaxOpen {
        incoming: bool,
    },
    /// Archivó un fax en la ficha de un paciente, o lo sacó de ella.
    FaxFiled {
        removed: bool,
    },
    /// Puso o quitó una etiqueta de cita en una llamada.
    CallTag {
        tag: Tag,
        removed: bool,
    },
    /// Agendó, movió o marcó una cita.
    Appointment {
        change: Log,
    },
    /// Se avisó a dirección de un acceso fuera de lo normal. La persona es de quien va el aviso.
    Alert {
        alert: Alert,
    },
    /// Cambió cuántos años se guardan las llamadas y los mensajes de la empresa.
    Retention {
        before: Periods,
        after: Periods,
    },
    /// Lo que se borró ese día por pasar del plazo. Sin persona: lo hace la aplicación.
    Purge {
        calls: i64,
        texts: i64,
    },
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ActivityEntry {
    id: String,
    at: DateTime<Utc>,
    /// Quién lo hizo. Vacío si fue el paciente o la propia aplicación.
    person: Option<String>,
    contact: Option<String>,
    /// Vacío: es de toda la empresa.
    location: Option<String>,
    #[serde(flatten)]
    #[schema(value_type = What)]
    what: Jsonb<What>,
}

/// Una línea del historial de un paciente, con los audios de esa llamada que esta persona puede oír.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ContactEvent {
    #[serde(flatten)]
    #[sqlx(flatten)]
    entry: ActivityEntry,
    /// Dejó un mensaje de voz que se puede escuchar.
    voicemail: bool,
    /// La conversación está grabada y esta persona tiene permiso para oírla.
    recording: bool,
}

/// Una opción de un filtro.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Choice {
    pub id: Uuid,
    pub name: String,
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
    /// Con quién consultó cada lista. Sin pedirlo no salen: son muchas y tapan lo demás.
    lists: Option<bool>,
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
         FROM contact_events x
         LEFT JOIN locations l ON l.id = x.location_id
         LEFT JOIN contacts c ON c.id = x.contact_id
         LEFT JOIN users u ON u.id = x.user_id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = x.organization_id
               AND (s.location_id IS NULL OR s.location_id = x.location_id))
           AND (x.what ->> 'kind' NOT IN ('listen', 'sign_in', 'rejected', 'list', 'cost', 'import', 'account', 'retention', 'purge') OR EXISTS (
             SELECT 1 FROM unnest($3::uuid[], $4::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = x.organization_id
               AND (s.location_id IS NULL OR s.location_id = x.location_id)))
           AND ($5::text IS NULL OR x.what ->> 'kind' = $5)
           AND ($6::uuid IS NULL OR x.location_id = $6)
           AND ($7::uuid IS NULL OR x.user_id = $7 OR EXISTS (
             SELECT 1 FROM call_answers a WHERE a.call_id::text = x.what ->> 'call_id' AND a.user_id = $7))
           AND ($8::text IS NULL OR strpos(lower(c.name), lower($8)) > 0)
           AND ($10 OR $5::text IS NOT NULL OR x.what ->> 'kind' <> 'list')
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
    .bind(filter.lists.unwrap_or(false))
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

/// Lo que pasó con un paciente: llamadas, mensajes y lo que hizo el equipo, con lo último arriba.
/// Quién miró su ficha o escuchó sus audios no va aquí: eso se consulta en Actividad.
#[utoipa::path(get, path = "/api/contacts/{id}/events", params(("id" = Uuid, Path)), responses(
    (status = OK, body = Vec<ContactEvent>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn contact_events(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<ContactEvent>>, AppError> {
    user.scope(Permission::SeeContacts)?;
    let mut connection = pool.acquire().await?;
    let (organization_id, location_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT organization_id, location_id FROM contacts WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *connection)
            .await?
            .ok_or(AppError::NotFound)?;
    if user
        .roles_with(Permission::SeeContacts, organization_id, location_id)
        .is_empty()
    {
        return Err(AppError::NotFound);
    }
    let entries = sqlx::query_as(
        "SELECT x.id, x.at, u.name AS person, c.name AS contact, l.name AS location, x.what,
                COALESCE(v.has_voicemail, false) AS voicemail,
                COALESCE(v.has_recording, false) AND $3 AS recording
         FROM contact_events x
         JOIN contacts c ON c.id = x.contact_id
         LEFT JOIN locations l ON l.id = x.location_id
         LEFT JOIN users u ON u.id = x.user_id
         LEFT JOIN voice_calls v
                ON x.what ->> 'kind' = 'call' AND v.call_id::text = x.what ->> 'call_id'
         WHERE x.contact_id = $1
           AND x.what ->> 'kind' IN ('call', 'outbound', 'task', 'correction', 'message', 'fax', 'appointment')
         ORDER BY x.at DESC, x.what ->> 'kind' = 'call' DESC, x.id DESC LIMIT $2",
    )
    .bind(id)
    .bind(MAX_ENTRIES as i64)
    .bind(
        !user
            .roles_with(Permission::HearRecordings, organization_id, location_id)
            .is_empty(),
    )
    .fetch_all(&mut *connection)
    .await?;
    audit::viewed(&mut connection, user.id, id).await?;
    Ok(Json(entries))
}
