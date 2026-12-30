//! Contactos y grabaciones, siempre limitados al alcance de cada persona.

use axum::{
    Json,
    extract::{Path, State},
    http::header,
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Permission, Scope},
    alerts, audit,
    auth::CurrentUser,
    error::{AppError, ErrorBody},
};

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Contact {
    id: Uuid,
    location_id: Uuid,
    location: String,
    name: String,
    phone: String,
    /// La clínica usa los mensajes de texto.
    texts: bool,
    /// La clínica usa la agenda de citas.
    agenda: bool,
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
        "SELECT c.id, c.location_id, l.name AS location, c.name, c.phone, c.notes, c.campaign, r.id AS recording_id,
                EXISTS (SELECT 1 FROM location_modules x
                        WHERE x.location_id = c.location_id AND x.module = 'texting') AS texts,
                EXISTS (SELECT 1 FROM location_modules x
                        WHERE x.location_id = c.location_id AND x.module = 'appointments') AS agenda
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
    let found = find_contacts(&pool, &user, None).await?;
    let organizations = user.scope(Permission::SeeContacts)?.organizations;
    let mut connection = pool.acquire().await?;
    audit::listed(
        &mut connection,
        user.id,
        &organizations,
        audit::List::Contacts,
    )
    .await?;
    Ok(Json(found))
}

#[derive(Deserialize, ToSchema)]
pub struct CallerPhone {
    #[schema(max_length = 32)]
    phone: String,
}

#[derive(Serialize, ToSchema)]
pub struct Caller {
    /// Vacío si nadie tiene ese teléfono, o lo comparten varios contactos.
    name: Option<String>,
}

/// Quién llama. El teléfono va en el cuerpo para que no quede escrito en ninguna dirección.
#[utoipa::path(post, path = "/api/caller", request_body = CallerPhone, responses(
    (status = OK, body = Caller),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn caller(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Json(body): Json<CallerPhone>,
) -> Result<Json<Caller>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let mut names: Vec<String> = sqlx::query_scalar(
        "SELECT c.name FROM contacts c
         WHERE c.phone = $3 AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = c.organization_id
               AND (s.location_id IS NULL OR s.location_id = c.location_id))
         LIMIT 2",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .bind(body.phone)
    .fetch_all(&pool)
    .await?;
    let name = names.pop().filter(|_| names.is_empty());
    Ok(Json(Caller { name }))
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
    let found = found.ok_or(AppError::NotFound)?;
    audit::viewed(&mut *pool.acquire().await?, user.id, id).await?;
    Ok(Json(found))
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
    let (organization_id, location_id, contact_id): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT organization_id, location_id, contact_id FROM recordings WHERE id = $1",
    )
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
        "INSERT INTO recording_access
             (recording_id, organization_id, location_id, contact_id, user_id, allowed, at)
         VALUES ($1, $2, $3, $4, $5, $6, COALESCE((SELECT now FROM demo_clock), now()))",
    )
    .bind(id)
    .bind(organization_id)
    .bind(location_id)
    .bind(contact_id)
    .bind(user.id)
    .bind(allowed)
    .execute(&pool)
    .await?;
    if !allowed {
        return Err(AppError::Forbidden);
    }
    alerts::heard(&mut *pool.acquire().await?, user.id).await;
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
