//! Verificación en dos pasos con códigos de un solo uso (TOTP, RFC 6238): los que dan las
//! aplicaciones de autenticación del móvil.

use anyhow::anyhow;
use aws_lc_rs::hmac;
use axum::{Json, extract::State, http::StatusCode};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    audit::{self, AccountChange},
    auth::{self, CurrentUser},
    error::{AppError, ErrorBody},
    routes::AppState,
};

/// Cada código vale treinta segundos.
const PERIOD: i64 = 30;
const SECRET_LEN: usize = 20;

/// El código de seis cifras de ese medio minuto.
pub fn code(secret: &[u8], step: i64) -> String {
    // SHA-1 es lo que entienden todas las aplicaciones de autenticación; aquí no es un riesgo.
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let tag = tag.as_ref();
    let offset = usize::from(tag[tag.len() - 1] & 0x0f);
    let number = u32::from_be_bytes([
        tag[offset] & 0x7f,
        tag[offset + 1],
        tag[offset + 2],
        tag[offset + 3],
    ]);
    format!("{:06}", number % 1_000_000)
}

pub fn step_at(seconds: i64) -> i64 {
    seconds.div_euclid(PERIOD)
}

/// El medio minuto al que corresponde el código, si vale. Se admite el anterior y el siguiente,
/// porque el reloj del móvil puede ir algo desviado, pero nunca uno ya usado ni otro más viejo.
pub fn accepted(secret: &[u8], given: &str, now: i64, last: Option<i64>) -> Option<i64> {
    let given: String = given.chars().filter(|c| !c.is_whitespace()).collect();
    if given.len() != 6 || !given.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    (now - 1..=now + 1)
        .filter(|step| last.is_none_or(|last| *step > last))
        .find(|step| same(code(secret, *step).as_bytes(), given.as_bytes()))
}

/// Compara sin salir antes al primer fallo.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// Como lo escriben las aplicaciones de autenticación.
pub fn base32(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut text = String::new();
    let (mut buffer, mut bits) = (0_u32, 0);
    for byte in bytes {
        buffer = buffer << 8 | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            text.push(char::from(LETTERS[(buffer >> bits) as usize & 31]));
        }
    }
    if bits > 0 {
        text.push(char::from(LETTERS[(buffer << (5 - bits)) as usize & 31]));
    }
    text
}

#[derive(Deserialize, ToSchema)]
pub struct WithPassword {
    #[schema(max_length = 128)]
    password: String,
}

#[derive(Serialize, ToSchema)]
pub struct Setup {
    /// La clave para escribirla a mano en la aplicación de autenticación.
    secret: String,
    /// La misma clave como enlace, para abrirla desde el propio móvil.
    uri: String,
}

async fn check_password(
    state: &AppState,
    user: &CurrentUser,
    password: String,
) -> Result<(), AppError> {
    if password.len() > 128 {
        return Err(AppError::BadCredentials);
    }
    auth::count_attempt(&state.pool, &user.email).await?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
    let matches = tokio::task::spawn_blocking(move || auth::password_matches(&password, &hash))
        .await
        .map_err(anyhow::Error::from)?;
    if !matches {
        audit::rejected(&mut *state.pool.acquire().await?, Some(user.id)).await?;
        return Err(AppError::BadCredentials);
    }
    sqlx::query("DELETE FROM login_attempts WHERE email = $1")
        .bind(&user.email)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn note(
    tx: &mut sqlx::PgConnection,
    user: &CurrentUser,
    change: AccountChange,
) -> sqlx::Result<()> {
    let mut organizations: Vec<Uuid> = user
        .grants
        .iter()
        .map(|grant| grant.organization_id)
        .collect();
    organizations.sort_unstable();
    organizations.dedup();
    for organization_id in organizations {
        audit::account(tx, user.id, organization_id, change, &user.name).await?;
    }
    Ok(())
}

/// Prepara una clave nueva. No vale para entrar hasta confirmar un código.
#[utoipa::path(post, path = "/api/two-step/start", request_body = WithPassword, responses(
    (status = OK, body = Setup),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = TOO_MANY_REQUESTS, body = ErrorBody),
))]
pub async fn start(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<WithPassword>,
) -> Result<Json<Setup>, AppError> {
    check_password(&state, &user, body.password).await?;
    let mut secret = [0_u8; SECRET_LEN];
    getrandom::fill(&mut secret).map_err(|error| anyhow!("sin números aleatorios: {error}"))?;
    sqlx::query("UPDATE users SET totp_pending = $2 WHERE id = $1")
        .bind(user.id)
        .bind(&secret[..])
        .execute(&state.pool)
        .await?;
    let secret = base32(&secret);
    // El correo solo lleva letras, cifras y signos que no hay que escapar salvo la arroba.
    let account = user.email.replace('@', "%40");
    Ok(Json(Setup {
        uri: format!("otpauth://totp/RC%20Connect:{account}?secret={secret}&issuer=RC%20Connect"),
        secret,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct Code {
    #[schema(max_length = 12)]
    code: String,
}

/// Con un código correcto, la verificación queda activada.
#[utoipa::path(post, path = "/api/two-step/confirm", request_body = Code, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
    (status = TOO_MANY_REQUESTS, body = ErrorBody),
))]
pub async fn confirm(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<Code>,
) -> Result<StatusCode, AppError> {
    auth::count_attempt(&state.pool, &user.email).await?;
    let mut tx = state.pool.begin().await?;
    let pending: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT totp_pending FROM users WHERE id = $1 FOR UPDATE")
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await?;
    let pending = pending.ok_or(AppError::Invalid("primero hay que pedir la clave"))?;
    let step = accepted(&pending, &body.code, step_at(Utc::now().timestamp()), None)
        .ok_or(AppError::Invalid("ese código no es correcto"))?;
    sqlx::query(
        "UPDATE users SET totp_secret = totp_pending, totp_pending = NULL, totp_last_step = $2 WHERE id = $1",
    )
    .bind(user.id)
    .bind(step)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM login_attempts WHERE email = $1")
        .bind(&user.email)
        .execute(&mut *tx)
        .await?;
    note(&mut tx, &user, AccountChange::TwoStepOn).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Quitarla pide la contraseña: no basta con encontrarse la sesión abierta.
#[utoipa::path(post, path = "/api/two-step/off", request_body = WithPassword, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = TOO_MANY_REQUESTS, body = ErrorBody),
))]
pub async fn off(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<WithPassword>,
) -> Result<StatusCode, AppError> {
    check_password(&state, &user, body.password).await?;
    let mut tx = state.pool.begin().await?;
    let had: bool = sqlx::query_scalar(
        "UPDATE users u SET totp_secret = NULL, totp_pending = NULL, totp_last_step = NULL
         FROM users before WHERE u.id = $1 AND before.id = u.id
         RETURNING before.totp_secret IS NOT NULL",
    )
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    if had {
        note(&mut tx, &user, AccountChange::TwoStepOff).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Los ejemplos del RFC 6238 para SHA-1, con sus seis últimas cifras.
    const SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn los_codigos_son_los_de_la_norma() {
        for (seconds, expected) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
        ] {
            assert_eq!(code(SECRET, step_at(seconds)), expected, "{seconds}");
        }
    }

    #[test]
    fn vale_el_codigo_de_ahora_y_los_vecinos_pero_no_uno_usado() {
        let now = step_at(1_111_111_109);
        let current = code(SECRET, now);
        assert_eq!(accepted(SECRET, &current, now, None), Some(now));
        // Con espacios, como lo enseñan algunas aplicaciones.
        assert_eq!(accepted(SECRET, "081 804", now, None), Some(now));
        assert_eq!(
            accepted(SECRET, &code(SECRET, now - 1), now, None),
            Some(now - 1)
        );
        assert_eq!(
            accepted(SECRET, &code(SECRET, now + 1), now, None),
            Some(now + 1)
        );
        assert_eq!(accepted(SECRET, &code(SECRET, now - 2), now, None), None);
        // El mismo código no vale dos veces, ni uno anterior al último aceptado.
        assert_eq!(accepted(SECRET, &current, now, Some(now)), None);
        assert_eq!(
            accepted(SECRET, &code(SECRET, now - 1), now, Some(now)),
            None
        );
        assert_eq!(
            accepted(SECRET, &code(SECRET, now + 1), now, Some(now)),
            Some(now + 1)
        );
        for wrong in ["", "12345", "1234567", "abcdef", "08180a"] {
            assert_eq!(accepted(SECRET, wrong, now, None), None, "{wrong}");
        }
    }

    #[test]
    fn la_clave_se_escribe_en_base32() {
        // Ejemplos del RFC 4648, sin relleno.
        for (bytes, text) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32(bytes.as_bytes()), text);
        }
        assert_eq!(base32(SECRET), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    }
}
