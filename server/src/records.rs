//! Contactos y grabaciones, siempre limitados al alcance de cada persona.

use axum::{
    Json,
    extract::{Path, State},
    http::header,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Permission, Scope},
    auth::CurrentUser,
    error::{AppError, ErrorBody},
};

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Contact {
    id: Uuid,
    location: String,
    name: String,
    phone: String,
    notes: String,
    campaign: Option<String>,
    /// Solo aparece si la persona puede escucharla.
    recording_id: Option<Uuid>,
}

async fn find_contacts(
    pool: &PgPool,
    user: &CurrentUser,
    id: Option<Uuid>,
) -> Result<Vec<Contact>, AppError> {
    let visible = user.scope(Permission::SeeContacts)?;
    let audible = Scope::of(&user.grants, Permission::HearRecordings);
    Ok(sqlx::query_as(
        "SELECT c.id, l.name AS location, c.name, c.phone, c.notes, c.campaign, r.id AS recording_id
         FROM contacts c
         JOIN locations l ON l.id = c.location_id
         LEFT JOIN recordings r ON r.contact_id = c.id AND EXISTS (
             SELECT 1 FROM unnest($3::uuid[], $4::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = c.organization_id
               AND (s.location_id IS NULL OR s.location_id = c.location_id))
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = c.organization_id
               AND (s.location_id IS NULL OR s.location_id = c.location_id))
           AND ($5::uuid IS NULL OR c.id = $5)
         ORDER BY c.location_id, c.id",
    )
    .bind(visible.organizations)
    .bind(visible.locations)
    .bind(audible.organizations)
    .bind(audible.locations)
    .bind(id)
    .fetch_all(pool)
    .await?)
}

#[utoipa::path(get, path = "/api/contacts", responses(
    (status = OK, body = Vec<Contact>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn contacts(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Contact>>, AppError> {
    Ok(Json(find_contacts(&pool, &user, None).await?))
}

#[utoipa::path(get, path = "/api/contacts/{id}", params(("id" = Uuid, Path)), responses(
    (status = OK, body = Contact),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn contact(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Contact>, AppError> {
    let found = find_contacts(&pool, &user, Some(id)).await?.pop();
    Ok(Json(found.ok_or(AppError::NotFound)?))
}

#[utoipa::path(get, path = "/api/recordings/{id}/audio", params(("id" = Uuid, Path)), responses(
    (status = OK, body = Vec<u8>, content_type = "audio/wav"),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn recording_audio(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let (organization_id, location_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT organization_id, location_id FROM recordings WHERE id = $1")
            .bind(id)
            .fetch_optional(&pool)
            .await?
            .ok_or(AppError::NotFound)?;
    let can = |permission| {
        !user
            .roles_with(permission, organization_id, location_id)
            .is_empty()
    };
    if !can(Permission::SeeContacts) {
        return Err(AppError::NotFound);
    }
    let allowed = can(Permission::HearRecordings);
    // Primero se anota: si no se puede registrar, no se entrega el audio.
    sqlx::query(
        "INSERT INTO recording_access (recording_id, user_id, allowed) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(user.id)
    .bind(allowed)
    .execute(&pool)
    .await?;
    if !allowed {
        return Err(AppError::Forbidden);
    }
    Ok(([(header::CONTENT_TYPE, "audio/wav")], demo_tone()))
}

/// Un segundo de tono: la demo no tiene conversaciones grabadas.
fn demo_tone() -> Vec<u8> {
    const RATE: u32 = 8_000;
    let samples = (0..RATE).map(|n| {
        let angle = f64::from(n) * 440.0 * std::f64::consts::TAU / f64::from(RATE);
        (angle.sin() * 6_000.0) as i16
    });
    let size = RATE * 2;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes()); // PCM
    wav.extend(1_u16.to_le_bytes()); // un canal
    wav.extend(RATE.to_le_bytes());
    wav.extend(size.to_le_bytes()); // bytes por segundo
    wav.extend(2_u16.to_le_bytes()); // bytes por muestra
    wav.extend(16_u16.to_le_bytes()); // bits por muestra
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.extend(samples.flat_map(i16::to_le_bytes));
    wav
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct RecordingAccess {
    id: i64,
    at: DateTime<Utc>,
    person: String,
    location: String,
    /// Sin nombre: no se sabe quién llamó.
    contact: Option<String>,
    /// Un mensaje de voz; si no, una grabación.
    voicemail: bool,
    allowed: bool,
}

#[utoipa::path(get, path = "/api/recording-access", responses(
    (status = OK, body = Vec<RecordingAccess>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn recording_access(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<RecordingAccess>>, AppError> {
    let scope = user.scope(Permission::SeeRecordingLog)?;
    let log = sqlx::query_as(
        "SELECT a.id, a.at, u.name AS person, l.name AS location, c.name AS contact,
                a.call_id IS NOT NULL AS voicemail, a.allowed
         FROM recording_access a
         JOIN users u ON u.id = a.user_id
         LEFT JOIN recordings r ON r.id = a.recording_id
         LEFT JOIN calls k ON k.id = a.call_id
         LEFT JOIN contacts c ON c.id = COALESCE(r.contact_id, k.contact_id)
         JOIN locations l ON l.id = COALESCE(r.location_id, k.location_id)
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY a.id DESC LIMIT 100",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(log))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PlatformOrganization {
    id: Uuid,
    name: String,
    timezone: String,
    locations: i64,
    people: i64,
}

#[utoipa::path(get, path = "/api/platform/organizations", responses(
    (status = OK, body = Vec<PlatformOrganization>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn platform_organizations(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<PlatformOrganization>>, AppError> {
    if !user.is_platform_admin {
        return Err(AppError::Forbidden);
    }
    let organizations = sqlx::query_as(
        "SELECT o.id, o.name, o.timezone,
                (SELECT count(*) FROM locations WHERE organization_id = o.id) AS locations,
                (SELECT count(DISTINCT user_id) FROM memberships WHERE organization_id = o.id) AS people
         FROM organizations o ORDER BY o.id",
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(organizations))
}
