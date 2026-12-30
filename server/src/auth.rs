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
    mail,
    modules::Module,
    people,
    routes::AppState,
    two_step,
};

const COOKIE: &str = "rc_session";
const SESSION_HOURS: i32 = 12;
const MAX_ATTEMPTS: i64 = 10;
/// Sin tocar la pantalla este tiempo, se bloquea. El teléfono sigue sonando.
const LOCK_SECONDS: u32 = 15 * 60;

/// Se comprueba cuando el correo no existe, para tardar lo mismo que si existiera.
static UNKNOWN_USER_HASH: LazyLock<String> =
    LazyLock::new(|| hash_password("nadie").expect("Argon2 con valores por defecto"));

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    Ok(Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|error| anyhow!("no se pudo proteger la contraseña: {error}"))?
        .to_string())
}

pub(crate) fn password_matches(password: &str, hash: &str) -> bool {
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
    /// Entró con una contraseña temporal: hasta que ponga la suya no ve nada.
    pub must_change_password: bool,
    /// Bloqueó la pantalla, o se bloqueó sola: hasta poner la contraseña solo le queda el teléfono.
    pub locked: bool,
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
        let (id, name, email, is_platform_admin, must_change_password, locked): (
            Uuid,
            String,
            String,
            bool,
            bool,
            bool,
        ) = sqlx::query_as(
            "SELECT u.id, u.name, u.email, u.is_platform_admin, u.must_change_password,
                    s.locked_at IS NOT NULL
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now() AND (NOT u.is_demo OR $2)",
        )
        .bind(token_hash(token))
        .bind(state.demo_mode)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(AppError::Unauthorized)?;
        let open = ["/api/me", "/api/password", "/api/logout"];
        if must_change_password && !open.contains(&parts.uri.path()) {
            return Err(AppError::Forbidden);
        }
        // Bloqueada, la sesión solo sirve para atender el teléfono y para desbloquear.
        let unlocked = ["/api/me", "/api/phone", "/api/lock", "/api/unlock"];
        if locked && !unlocked.contains(&parts.uri.path()) {
            return Err(AppError::Locked);
        }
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
            must_change_password,
            locked,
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
    /// El código del móvil, si la cuenta tiene verificación en dos pasos.
    #[serde(default)]
    #[schema(max_length = 12)]
    code: Option<String>,
}

#[utoipa::path(post, path = "/api/login", request_body = Login, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = PRECONDITION_REQUIRED, body = ErrorBody, description = "La contraseña es correcta; falta el código del móvil"),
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
    let body_code = body.code.filter(|code| !code.trim().is_empty());

    let user: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT id, password_hash, CASE WHEN recovery_expires_at > now() THEN recovery_hash END
         FROM users WHERE email = $1 AND (NOT is_demo OR $2)",
    )
    .bind(&email)
    .bind(state.demo_mode)
    .fetch_optional(&state.pool)
    .await?;
    let known = user.as_ref().map(|(id, ..)| *id);
    // Argon2 es lento a propósito: se hace aparte para no frenar al resto.
    let user_id = tokio::task::spawn_blocking(move || match user {
        // La de siempre o, si pidió recuperarla, la temporal que le llegó por correo.
        Some((id, hash, recovery)) => {
            if password_matches(&body.password, &hash) {
                Some((id, false))
            } else {
                recovery
                    .is_some_and(|recovery| password_matches(&body.password, &recovery))
                    .then_some((id, true))
            }
        }
        None => {
            password_matches(&body.password, &UNKNOWN_USER_HASH);
            None
        }
    })
    .await
    .map_err(anyhow::Error::from)?;
    let Some((user_id, recovered)) = user_id else {
        audit::rejected(&mut *state.pool.acquire().await?, known).await?;
        tracing::warn!("entrada rechazada");
        return Err(AppError::BadCredentials);
    };
    // Con verificación en dos pasos, la contraseña sola no basta.
    let (secret, last): (Option<Vec<u8>>, Option<i64>) =
        sqlx::query_as("SELECT totp_secret, totp_last_step FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&state.pool)
            .await?;
    let step = match (secret, body_code) {
        (None, _) => None,
        (Some(_), None) => return Err(AppError::CodeNeeded),
        (Some(secret), Some(code)) => {
            let now = two_step::step_at(chrono::Utc::now().timestamp());
            let Some(step) = two_step::accepted(&secret, &code, now, last) else {
                audit::rejected(&mut *state.pool.acquire().await?, Some(user_id)).await?;
                tracing::warn!("código rechazado");
                return Err(AppError::BadCredentials);
            };
            Some(step)
        }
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
    if let Some(step) = step {
        // El mismo código no vale para entrar otra vez.
        sqlx::query("UPDATE users SET totp_last_step = $2 WHERE id = $1")
            .bind(user_id)
            .bind(step)
            .execute(&mut *tx)
            .await?;
    }
    if recovered {
        // Con la temporal no se sigue hasta poner una nueva.
        sqlx::query("UPDATE users SET must_change_password = true WHERE id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    }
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
pub(crate) async fn count_attempt(pool: &PgPool, email: &str) -> Result<(), AppError> {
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

/// Esconde los datos hasta que vuelva a poner su contraseña. La sesión sigue: el teléfono no se apaga.
#[utoipa::path(post, path = "/api/lock", responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
))]
pub async fn lock(
    State(state): State<AppState>,
    _user: CurrentUser,
    jar: CookieJar,
) -> Result<StatusCode, AppError> {
    let token = jar.get(COOKIE).ok_or(AppError::Unauthorized)?.value();
    sqlx::query(
        "UPDATE sessions SET locked_at = now() WHERE token_hash = $1 AND locked_at IS NULL",
    )
    .bind(token_hash(token))
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct Unlock {
    #[schema(max_length = 128)]
    password: String,
}

/// Los intentos cuentan igual que al entrar: demasiados seguidos y hay que esperar.
#[utoipa::path(post, path = "/api/unlock", request_body = Unlock, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = TOO_MANY_REQUESTS, body = ErrorBody),
))]
pub async fn unlock(
    State(state): State<AppState>,
    user: CurrentUser,
    jar: CookieJar,
    Json(body): Json<Unlock>,
) -> Result<StatusCode, AppError> {
    let token = jar.get(COOKIE).ok_or(AppError::Unauthorized)?.value();
    if body.password.len() > 128 {
        return Err(AppError::BadCredentials);
    }
    count_attempt(&state.pool, &user.email).await?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
    let matches = tokio::task::spawn_blocking(move || password_matches(&body.password, &hash))
        .await
        .map_err(anyhow::Error::from)?;
    if !matches {
        audit::rejected(&mut *state.pool.acquire().await?, Some(user.id)).await?;
        return Err(AppError::BadCredentials);
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM login_attempts WHERE email = $1")
        .bind(&user.email)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE sessions SET locked_at = NULL WHERE token_hash = $1")
        .bind(token_hash(token))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Membership {
    organization_id: Uuid,
    organization: String,
    /// Sin sede: vale para toda la empresa.
    location: Option<String>,
    role: Role,
    can_hear_recordings: bool,
}

pub async fn memberships(pool: &PgPool, user_id: Uuid) -> Result<Vec<Membership>, sqlx::Error> {
    sqlx::query_as(
        "SELECT o.id AS organization_id, o.name AS organization, l.name AS location, m.role, m.can_hear_recordings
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
    /// Tiene que poner su propia contraseña antes de seguir.
    must_change_password: bool,
    /// La pantalla está bloqueada: solo queda el teléfono hasta que ponga su contraseña.
    locked: bool,
    /// Entra con contraseña y con un código del móvil.
    two_step: bool,
    /// Segundos sin tocar la pantalla tras los que se bloquea sola.
    lock_after_seconds: u32,
    memberships: Vec<Membership>,
    /// Lo que usa alguna de las clínicas que atiende. La pantalla esconde el resto.
    modules: Vec<Module>,
}

#[utoipa::path(get, path = "/api/me", responses(
    (status = OK, body = Me),
    (status = UNAUTHORIZED, body = ErrorBody),
))]
pub async fn me(State(state): State<AppState>, user: CurrentUser) -> Result<Json<Me>, AppError> {
    let scope = Scope::of(&user.grants, Permission::SeeContacts);
    let modules = sqlx::query_scalar(
        "SELECT DISTINCT x.module FROM location_modules x JOIN locations l ON l.id = x.location_id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY x.module",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&state.pool)
    .await?;
    let two_step = sqlx::query_scalar("SELECT totp_secret IS NOT NULL FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(Me {
        modules,
        memberships: memberships(&state.pool, user.id).await?,
        name: user.name,
        email: user.email,
        is_platform_admin: user.is_platform_admin,
        must_change_password: user.must_change_password,
        locked: user.locked,
        lock_after_seconds: LOCK_SECONDS,
        two_step,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct Forgot {
    #[schema(max_length = 254)]
    email: String,
}

/// Quien olvidó su contraseña recibe una temporal por correo. Contesta siempre lo mismo, exista o
/// no la cuenta. La contraseña de siempre sigue valiendo: pedirlo en nombre de otro no le quita nada.
#[utoipa::path(post, path = "/api/password/forgot", request_body = Forgot, responses(
    (status = NO_CONTENT),
))]
pub async fn forgot(
    State(state): State<AppState>,
    Json(body): Json<Forgot>,
) -> Result<StatusCode, AppError> {
    let email = body.email.trim().to_lowercase();
    let password = people::new_password()?;
    // Se calcula también cuando la cuenta no existe, para tardar lo mismo.
    let hash = {
        let password = password.clone();
        tokio::task::spawn_blocking(move || hash_password(&password))
            .await
            .map_err(anyhow::Error::from)??
    };
    if email.len() > 254 {
        return Ok(StatusCode::NO_CONTENT);
    }
    let mut tx = state.pool.begin().await?;
    // Las cuentas de la demo no: sus avisos se enseñan en pantalla. Una petición cada cinco minutos.
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE users u
         SET recovery_hash = $2, recovery_expires_at = now() + interval '30 minutes',
             recovery_asked_at = now()
         FROM (SELECT user_id, (array_agg(organization_id ORDER BY organization_id))[1] AS organization_id
               FROM memberships GROUP BY user_id) m
         JOIN organizations o ON o.id = m.organization_id
         WHERE u.id = m.user_id AND u.email = $1 AND NOT u.is_demo
           AND (u.recovery_asked_at IS NULL OR u.recovery_asked_at < now() - interval '5 minutes')
         RETURNING m.organization_id, o.default_locale",
    )
    .bind(&email)
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((organization_id, locale)) = found {
        let (subject, text) = if locale == "en" {
            (
                "Temporary password for RC Connect",
                format!(
                    "Someone asked to recover access to your account.\n\nTemporary password: {password}\n\nIt works for 30 minutes, and after signing in you will choose a new one. If it was not you, do nothing: your usual password still works."
                ),
            )
        } else {
            (
                "Contraseña temporal de RC Connect",
                format!(
                    "Alguien pidió recuperar el acceso a tu cuenta.\n\nContraseña temporal: {password}\n\nVale 30 minutos y, al entrar, tendrás que poner una nueva. Si no fuiste tú, no hagas nada: tu contraseña de siempre sigue valiendo."
                ),
            )
        };
        mail::queue(&mut tx, organization_id, &email, subject, &text).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

const MIN_PASSWORD: usize = 12;

/// Por qué no vale una contraseña nueva, si no vale.
pub fn password_problem(current: &str, new: &str) -> Option<&'static str> {
    let length = new.chars().count();
    if length < MIN_PASSWORD || new.len() > 128 {
        Some("la contraseña nueva va de 12 a 128 caracteres")
    } else if new == current {
        Some("la contraseña nueva tiene que ser distinta")
    } else {
        None
    }
}

#[derive(Deserialize, ToSchema)]
pub struct NewPassword {
    #[schema(max_length = 128)]
    current: String,
    #[schema(min_length = 12, max_length = 128)]
    new: String,
}

/// Cada persona cambia la suya. Cierra sus otras sesiones.
#[utoipa::path(post, path = "/api/password", request_body = NewPassword, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
    (status = TOO_MANY_REQUESTS, body = ErrorBody),
))]
pub async fn change_password(
    State(state): State<AppState>,
    jar: CookieJar,
    user: CurrentUser,
    Json(body): Json<NewPassword>,
) -> Result<StatusCode, AppError> {
    if body.current.len() > 128 {
        return Err(AppError::Invalid("la contraseña actual no es correcta"));
    }
    if let Some(problem) = password_problem(&body.current, &body.new) {
        return Err(AppError::Invalid(problem));
    }
    count_attempt(&state.pool, &user.email).await?;
    let (hash, recovery): (String, Option<String>) = sqlx::query_as(
        "SELECT password_hash, CASE WHEN recovery_expires_at > now() THEN recovery_hash END
         FROM users WHERE id = $1",
    )
    .bind(user.id)
    .fetch_one(&state.pool)
    .await?;
    let new_hash = tokio::task::spawn_blocking(move || {
        (password_matches(&body.current, &hash)
            || recovery.is_some_and(|recovery| password_matches(&body.current, &recovery)))
        .then(|| hash_password(&body.new))
    })
    .await
    .map_err(anyhow::Error::from)?
    .ok_or(AppError::Invalid("la contraseña actual no es correcta"))??;
    let token = jar.get(COOKIE).ok_or(AppError::Unauthorized)?.value();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, must_change_password = false,
                recovery_hash = NULL, recovery_expires_at = NULL
         WHERE id = $1",
    )
    .bind(user.id)
    .bind(new_hash)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(user.id)
        .bind(token_hash(token))
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM login_attempts WHERE email = $1")
        .bind(&user.email)
        .execute(&mut *tx)
        .await?;
    let mut organizations: Vec<Uuid> = user
        .grants
        .iter()
        .map(|grant| grant.organization_id)
        .collect();
    organizations.sort_unstable();
    organizations.dedup();
    for organization_id in organizations {
        let change = audit::AccountChange::Password;
        audit::account(&mut tx, user.id, organization_id, change, &user.name).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
