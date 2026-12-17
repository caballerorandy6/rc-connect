//! Entrada con contraseña y sesiones que se pueden revocar.

use std::sync::LazyLock;

use anyhow::anyhow;
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{StatusCode, request::Parts},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Grant, Permission, Role, Scope},
    audit,
    error::{AppError, ErrorBody},
    routes::AppState,
};

const COOKIE: &str = "rc_session";
const SESSION_HOURS: i32 = 12;
const MAX_ATTEMPTS: i64 = 10;

/// Se comprueba cuando el correo no existe, para tardar lo mismo que si existiera.
static UNKNOWN_USER_HASH: LazyLock<String> =
    LazyLock::new(|| hash_password("nadie").expect("Argon2 con valores por defecto"));

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    Ok(Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|error| anyhow!("no se pudo proteger la contraseña: {error}"))?
        .to_string())
}

fn password_matches(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// La persona que hace la petición. Pedirla en una ruta exige haber iniciado sesión.
pub struct CurrentUser {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub is_platform_admin: bool,
    pub grants: Vec<Grant>,
}

impl CurrentUser {
    /// Dónde puede usar un permiso; si no lo tiene en ningún sitio, se rechaza.
    pub fn scope(&self, permission: Permission) -> Result<Scope, AppError> {
        let scope = Scope::of(&self.grants, permission);
        if scope.is_empty() {
            Err(AppError::Forbidden)
        } else {
            Ok(scope)
        }
    }

    /// Los roles que le dan un permiso en una sede concreta.
    pub fn roles_with(
        &self,
        permission: Permission,
        organization_id: Uuid,
        location_id: Uuid,
    ) -> Vec<Role> {
        self.grants
            .iter()
            .filter(|grant| grant.covers(organization_id, location_id) && grant.allows(permission))
            .map(|grant| grant.role)
            .collect()
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar.get(COOKIE).ok_or(AppError::Unauthorized)?.value();
        let (id, name, email, is_platform_admin): (Uuid, String, String, bool) = sqlx::query_as(
            "SELECT u.id, u.name, u.email, u.is_platform_admin
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now() AND (NOT u.is_demo OR $2)",
        )
        .bind(token_hash(token))
        .bind(state.demo_mode)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(AppError::Unauthorized)?;
        let grants = sqlx::query_as(
            "SELECT organization_id, location_id, role, can_hear_recordings
             FROM memberships WHERE user_id = $1",
        )
        .bind(id)
        .fetch_all(&state.pool)
        .await?;
        Ok(Self {
            id,
            name,
            email,
            is_platform_admin,
            grants,
        })
    }
}

#[derive(Deserialize, ToSchema)]
pub struct Login {
    #[schema(max_length = 254)]
    email: String,
    #[schema(max_length = 128)]
    password: String,
}

#[utoipa::path(post, path = "/api/login", request_body = Login, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = TOO_MANY_REQUESTS, body = ErrorBody),
))]
pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<Login>,
) -> Result<(CookieJar, StatusCode), AppError> {
    let email = body.email.trim().to_lowercase();
    if email.len() > 254 || body.password.len() > 128 {
        return Err(AppError::BadCredentials);
    }
    count_attempt(&state.pool, &email).await?;

    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, password_hash FROM users WHERE email = $1 AND (NOT is_demo OR $2)",
    )
    .bind(&email)
    .bind(state.demo_mode)
    .fetch_optional(&state.pool)
    .await?;
    let known = user.as_ref().map(|(id, _)| *id);
    // Argon2 es lento a propósito: se hace aparte para no frenar al resto.
    let user_id = tokio::task::spawn_blocking(move || match user {
        Some((id, hash)) => password_matches(&body.password, &hash).then_some(id),
        None => {
            password_matches(&body.password, &UNKNOWN_USER_HASH);
            None
        }
    })
    .await
    .map_err(anyhow::Error::from)?;
    let Some(user_id) = user_id else {
        audit::rejected(&mut *state.pool.acquire().await?, known).await?;
        tracing::warn!("entrada rechazada");
        return Err(AppError::BadCredentials);
    };

    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| anyhow!("sin números aleatorios: {error}"))?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM login_attempts WHERE email = $1")
        .bind(&email)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         VALUES ($1, $2, now() + make_interval(hours => $3))",
    )
    .bind(token_hash(&token))
    .bind(user_id)
    .bind(SESSION_HOURS)
    .execute(&mut *tx)
    .await?;
    audit::signed_in(&mut tx, user_id).await?;
    tx.commit().await?;

    let cookie = Cookie::build((COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        // La demo local no usa HTTPS.
        .secure(!state.demo_mode);
    Ok((jar.add(cookie), StatusCode::NO_CONTENT))
}

/// Cuenta antes de comprobar la contraseña: así los intentos simultáneos también cuentan.
async fn count_attempt(pool: &PgPool, email: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM login_attempts WHERE at < now() - interval '15 minutes'")
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO login_attempts (email) VALUES ($1)")
        .bind(email)
        .execute(pool)
        .await?;
    let attempts: i64 = sqlx::query_scalar("SELECT count(*) FROM login_attempts WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await?;
    if attempts > MAX_ATTEMPTS {
        return Err(AppError::TooManyAttempts);
    }
    Ok(())
}

#[utoipa::path(post, path = "/api/logout", responses((status = NO_CONTENT)))]
pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AppError> {
    if let Some(cookie) = jar.get(COOKIE) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(token_hash(cookie.value()))
            .execute(&state.pool)
            .await?;
    }
    let jar = jar.remove(Cookie::build(COOKIE).path("/"));
    Ok((jar, StatusCode::NO_CONTENT))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Membership {
    organization: String,
    /// Sin sede: vale para toda la empresa.
    location: Option<String>,
    role: Role,
    can_hear_recordings: bool,
}

pub async fn memberships(pool: &PgPool, user_id: Uuid) -> Result<Vec<Membership>, sqlx::Error> {
    sqlx::query_as(
        "SELECT o.name AS organization, l.name AS location, m.role, m.can_hear_recordings
         FROM memberships m
         JOIN organizations o ON o.id = m.organization_id
         LEFT JOIN locations l ON l.id = m.location_id
         WHERE m.user_id = $1
         ORDER BY m.organization_id, m.location_id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

#[derive(Serialize, ToSchema)]
pub struct Me {
    name: String,
    email: String,
    is_platform_admin: bool,
    memberships: Vec<Membership>,
}

#[utoipa::path(get, path = "/api/me", responses(
    (status = OK, body = Me),
    (status = UNAUTHORIZED, body = ErrorBody),
))]
pub async fn me(State(state): State<AppState>, user: CurrentUser) -> Result<Json<Me>, AppError> {
    Ok(Json(Me {
        memberships: memberships(&state.pool, user.id).await?,
        name: user.name,
        email: user.email,
        is_platform_admin: user.is_platform_admin,
    }))
}
