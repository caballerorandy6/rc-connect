//! Las personas de cada empresa: quién entra y qué puede hacer en cada clínica. Solo dirección.

use std::collections::BTreeSet;

use anyhow::anyhow;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Permission, Role},
    activity::Choice,
    audit::{self, AccountChange},
    auth::{self, CurrentUser},
    error::{AppError, ErrorBody},
};

/// Sin letras ni cifras que se confundan al dictarlas: ni «l», ni «1», ni «o», ni «0».
const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// Dieciséis caracteres en cuatro grupos, a partir de bytes al azar.
pub fn temporary_password(bytes: [u8; 16]) -> String {
    let letters: Vec<char> = bytes
        .iter()
        .map(|byte| ALPHABET[usize::from(*byte) % ALPHABET.len()] as char)
        .collect();
    let groups: Vec<String> = letters
        .chunks(4)
        .map(|group| group.iter().collect())
        .collect();
    groups.join("-")
}

pub(crate) fn new_password() -> anyhow::Result<String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow!("sin números aleatorios: {error}"))?;
    Ok(temporary_password(bytes))
}

/// Lo que una persona puede hacer en una clínica, o en toda la empresa si no hay clínica.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct Access {
    location_id: Option<Uuid>,
    role: Role,
    can_hear_recordings: bool,
}

/// Qué permisos se pueden dar desde la pantalla. Dirección no se da ni se quita aquí.
pub fn check(access: &[Access], locations: &[Uuid]) -> Result<(), &'static str> {
    let mut places = BTreeSet::new();
    for entry in access {
        match (entry.role, entry.location_id) {
            (Role::Owner, _) => return Err("dirección no se asigna desde aquí"),
            (Role::Supervisor | Role::Reception, None) => {
                return Err("supervisión y recepción van siempre en una clínica");
            }
            (Role::Marketing, _) if entry.can_hear_recordings => {
                return Err("marketing no escucha grabaciones");
            }
            (_, Some(location)) if !locations.contains(&location) => {
                return Err("esa clínica no es de esta empresa");
            }
            _ => {}
        }
        if !places.insert(entry.location_id) {
            return Err("cada clínica va una sola vez");
        }
    }
    Ok(())
}

#[derive(Serialize, ToSchema)]
pub struct Person {
    id: Uuid,
    name: String,
    email: String,
    /// Es quien consulta: no cambia sus propios permisos.
    is_you: bool,
    /// Dirige la empresa: sus permisos no se tocan desde aquí.
    is_owner: bool,
    /// Todavía no ha cambiado la contraseña temporal.
    pending: bool,
    /// Su puesto de teléfono, si atiende llamadas.
    extension: Option<String>,
    access: Vec<Access>,
}

#[derive(Serialize, ToSchema)]
pub struct Team {
    organization_id: Uuid,
    organization: String,
    locations: Vec<Choice>,
    people: Vec<Person>,
}

/// Las empresas que dirige; sin ninguna, se rechaza.
fn owned(user: &CurrentUser) -> Result<Vec<Uuid>, AppError> {
    Ok(user.scope(Permission::ManagePeople)?.organizations)
}

fn owns(user: &CurrentUser, organization_id: Uuid) -> Result<(), AppError> {
    if owned(user)?.contains(&organization_id) {
        Ok(())
    } else {
        Err(AppError::NotFound)
    }
}

async fn locations(
    connection: &mut PgConnection,
    organization_id: Uuid,
) -> sqlx::Result<Vec<Choice>> {
    sqlx::query_as("SELECT id, name FROM locations WHERE organization_id = $1 ORDER BY id")
        .bind(organization_id)
        .fetch_all(connection)
        .await
}

#[utoipa::path(get, path = "/api/people", responses(
    (status = OK, body = Vec<Team>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn people(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Team>>, AppError> {
    let mut connection = pool.acquire().await?;
    let mut teams = Vec::new();
    for organization_id in owned(&user)? {
        let organization = sqlx::query_scalar("SELECT name FROM organizations WHERE id = $1")
            .bind(organization_id)
            .fetch_one(&mut *connection)
            .await?;
        let rows: Vec<(Uuid, String, String, bool, Option<String>)> = sqlx::query_as(
            "SELECT DISTINCT u.id, u.name, u.email, u.must_change_password, u.extension
             FROM users u JOIN memberships m ON m.user_id = u.id
             WHERE m.organization_id = $1 ORDER BY u.name, u.id",
        )
        .bind(organization_id)
        .fetch_all(&mut *connection)
        .await?;
        let mut people = Vec::with_capacity(rows.len());
        for (id, name, email, pending, extension) in rows {
            let access: Vec<Access> = sqlx::query_as(
                "SELECT location_id, role, can_hear_recordings FROM memberships
                 WHERE user_id = $1 AND organization_id = $2 ORDER BY location_id NULLS FIRST",
            )
            .bind(id)
            .bind(organization_id)
            .fetch_all(&mut *connection)
            .await?;
            people.push(Person {
                id,
                name,
                email,
                is_you: id == user.id,
                is_owner: access.iter().any(|entry| entry.role == Role::Owner),
                pending,
                extension,
                access,
            });
        }
        teams.push(Team {
            organization_id,
            organization,
            locations: locations(&mut connection, organization_id).await?,
            people,
        });
    }
    Ok(Json(teams))
}

#[derive(Deserialize, ToSchema)]
pub struct NewPerson {
    organization_id: Uuid,
    #[schema(min_length = 1, max_length = 80)]
    name: String,
    #[schema(max_length = 254)]
    email: String,
    access: Vec<Access>,
}

/// La contraseña temporal. Solo se enseña esta vez: no se guarda en claro.
#[derive(Serialize, ToSchema)]
pub struct Temporary {
    password: String,
}

async fn checked(
    tx: &mut PgConnection,
    organization_id: Uuid,
    access: &[Access],
) -> Result<(), AppError> {
    let places: Vec<Uuid> = locations(tx, organization_id)
        .await?
        .into_iter()
        .map(|choice| choice.id)
        .collect();
    check(access, &places).map_err(AppError::Invalid)
}

async fn grant(
    tx: &mut PgConnection,
    user_id: Uuid,
    organization_id: Uuid,
    access: &[Access],
) -> sqlx::Result<()> {
    for entry in access {
        sqlx::query(
            "INSERT INTO memberships (user_id, organization_id, location_id, role, can_hear_recordings)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(user_id)
        .bind(organization_id)
        .bind(entry.location_id)
        .bind(entry.role)
        .bind(entry.can_hear_recordings)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Deja a la persona con puesto de teléfono si atiende alguna clínica o dirige, y sin él si no.
/// El puesto es el primero libre del 101 al 199, los que conoce la centralita.
async fn seat(tx: &mut PgConnection, user_id: Uuid) -> Result<(), AppError> {
    // De uno en uno: dos altas a la vez no se llevan el mismo puesto.
    sqlx::query("SELECT pg_advisory_xact_lock(7101)")
        .execute(&mut *tx)
        .await?;
    let (needs, has): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM memberships WHERE user_id = u.id
                        AND role IN ('reception', 'supervisor', 'owner')),
                u.extension IS NOT NULL
         FROM users u WHERE u.id = $1",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    if needs == has {
        return Ok(());
    }
    let free: Option<String> = if needs {
        let free: Option<String> = sqlx::query_scalar(
            "SELECT min(n)::text FROM generate_series(101, 199) n
             WHERE n::text NOT IN (SELECT extension FROM users WHERE extension IS NOT NULL)",
        )
        .fetch_one(&mut *tx)
        .await?;
        Some(free.ok_or(AppError::Invalid("no quedan puestos de teléfono libres"))?)
    } else {
        None
    };
    sqlx::query("UPDATE users SET extension = $2 WHERE id = $1")
        .bind(user_id)
        .bind(free)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// El nombre sin espacios de sobra y el correo en minúsculas, o por qué no valen.
fn name_and_email<'a>(name: &'a str, email: &str) -> Result<(&'a str, String), &'static str> {
    let name = name.trim();
    let email = email.trim().to_lowercase();
    if name.is_empty() || name.chars().count() > 80 {
        return Err("el nombre va de 1 a 80 caracteres");
    }
    let (local, domain) = email.split_once('@').unwrap_or_default();
    if email.len() > 254 || local.is_empty() || !domain.contains('.') || email.contains(' ') {
        return Err("el correo no es válido");
    }
    Ok((name, email))
}

/// Da de alta una empresa de verdad y su primera cuenta de dirección. Devuelve la contraseña
/// temporal: la persona pone la suya al entrar. El resto de cuentas las crea ella desde «Equipo».
/// No hay pantalla para esto a propósito: quien puede crear empresas es quien administra el servidor.
pub async fn first_owner(
    pool: &PgPool,
    organization: &str,
    name: &str,
    email: &str,
) -> anyhow::Result<String> {
    let organization = organization.trim();
    if organization.is_empty() || organization.chars().count() > 80 {
        return Err(anyhow!("el nombre de la empresa va de 1 a 80 caracteres"));
    }
    let (name, email) = name_and_email(name, email).map_err(|problem| anyhow!(problem))?;
    let password = new_password()?;
    let hash = {
        let password = password.clone();
        tokio::task::spawn_blocking(move || auth::hash_password(&password)).await??
    };
    let mut tx = pool.begin().await?;
    let organization_id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO organizations (id, name, timezone, default_locale)
         VALUES (gen_random_uuid(), $1, 'America/Chicago', 'es')
         ON CONFLICT (name) DO NOTHING RETURNING id",
    )
    .bind(organization)
    .fetch_optional(&mut *tx)
    .await?;
    let organization_id =
        organization_id.ok_or_else(|| anyhow!("ya hay una empresa con ese nombre"))?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO users (id, name, email, password_hash, must_change_password)
         VALUES (gen_random_uuid(), $1, $2, $3, true)
         ON CONFLICT (email) DO NOTHING RETURNING id",
    )
    .bind(name)
    .bind(&email)
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or_else(|| anyhow!("ese correo ya tiene una cuenta"))?;
    sqlx::query(
        "INSERT INTO memberships (user_id, organization_id, location_id, role, can_hear_recordings)
         VALUES ($1, $2, NULL, 'owner', false)",
    )
    .bind(id)
    .bind(organization_id)
    .execute(&mut *tx)
    .await?;
    seat(&mut tx, id)
        .await
        .map_err(|_| anyhow!("no quedan puestos de teléfono libres"))?;
    audit::account(&mut tx, id, organization_id, AccountChange::Created, name).await?;
    tx.commit().await?;
    Ok(password)
}

/// Crea la cuenta de quien administra el servicio: pone los números de las clínicas y no ve
/// contactos, pagos ni grabaciones. Devuelve la contraseña temporal.
pub async fn platform_admin(pool: &PgPool, name: &str, email: &str) -> anyhow::Result<String> {
    let (name, email) = name_and_email(name, email).map_err(|problem| anyhow!(problem))?;
    let password = new_password()?;
    let hash = {
        let password = password.clone();
        tokio::task::spawn_blocking(move || auth::hash_password(&password)).await??
    };
    let made = sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, is_platform_admin, must_change_password)
         VALUES (gen_random_uuid(), $1, $2, $3, true, true) ON CONFLICT (email) DO NOTHING",
    )
    .bind(name)
    .bind(&email)
    .bind(hash)
    .execute(pool)
    .await?
    .rows_affected();
    if made == 0 {
        return Err(anyhow!("ese correo ya tiene una cuenta"));
    }
    Ok(password)
}

#[utoipa::path(post, path = "/api/people", request_body = NewPerson, responses(
    (status = OK, body = Temporary),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn add(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Json(body): Json<NewPerson>,
) -> Result<Json<Temporary>, AppError> {
    owns(&user, body.organization_id)?;
    let (name, email) = name_and_email(&body.name, &body.email).map_err(AppError::Invalid)?;
    if body.access.is_empty() {
        return Err(AppError::Invalid("hay que dar al menos un permiso"));
    }
    let password = new_password()?;
    let hash = {
        let password = password.clone();
        tokio::task::spawn_blocking(move || auth::hash_password(&password))
            .await
            .map_err(anyhow::Error::from)??
    };
    let mut tx = pool.begin().await?;
    checked(&mut tx, body.organization_id, &body.access).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO users (id, name, email, password_hash, is_demo, must_change_password)
         SELECT gen_random_uuid(), $1, $2, $3, o.is_demo, true FROM organizations o WHERE o.id = $4
         ON CONFLICT (email) DO NOTHING RETURNING id",
    )
    .bind(name)
    .bind(&email)
    .bind(hash)
    .bind(body.organization_id)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or(AppError::Invalid("ese correo ya tiene una cuenta"))?;
    grant(&mut tx, id, body.organization_id, &body.access).await?;
    seat(&mut tx, id).await?;
    audit::account(
        &mut tx,
        user.id,
        body.organization_id,
        AccountChange::Created,
        name,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(Temporary { password }))
}

/// Alguien de esa empresa a quien dirección puede cambiar: ni a sí misma ni a otra dirección.
async fn member(
    tx: &mut PgConnection,
    user: &CurrentUser,
    organization_id: Uuid,
    id: Uuid,
) -> Result<String, AppError> {
    owns(user, organization_id)?;
    let found: Option<(String, bool)> = sqlx::query_as(
        "SELECT u.name, bool_or(m.role = 'owner') FROM users u JOIN memberships m ON m.user_id = u.id
         WHERE u.id = $1 AND m.organization_id = $2 GROUP BY u.id",
    )
    .bind(id)
    .bind(organization_id)
    .fetch_optional(tx)
    .await?;
    let (name, is_owner) = found.ok_or(AppError::NotFound)?;
    if is_owner || id == user.id {
        return Err(AppError::Forbidden);
    }
    Ok(name)
}

#[derive(Deserialize, ToSchema)]
pub struct NewAccess {
    organization_id: Uuid,
    /// Vacío: deja de tener acceso a esta empresa.
    access: Vec<Access>,
}

#[utoipa::path(put, path = "/api/people/{id}/access", params(("id" = Uuid, Path)),
    request_body = NewAccess, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_access(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewAccess>,
) -> Result<StatusCode, AppError> {
    let mut tx = pool.begin().await?;
    let name = member(&mut tx, &user, body.organization_id, id).await?;
    checked(&mut tx, body.organization_id, &body.access).await?;
    let before: Vec<Access> = sqlx::query_as(
        "DELETE FROM memberships WHERE user_id = $1 AND organization_id = $2
         RETURNING location_id, role, can_hear_recordings",
    )
    .bind(id)
    .bind(body.organization_id)
    .fetch_all(&mut *tx)
    .await?;
    grant(&mut tx, id, body.organization_id, &body.access).await?;
    seat(&mut tx, id).await?;
    let same =
        before.len() == body.access.len() && before.iter().all(|entry| body.access.contains(entry));
    if !same {
        let change = if body.access.is_empty() {
            // Quien ya no tiene permisos tampoco sigue dentro.
            sqlx::query("DELETE FROM sessions WHERE user_id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            AccountChange::Removed
        } else {
            AccountChange::Access
        };
        audit::account(&mut tx, user.id, body.organization_id, change, &name).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct Reset {
    organization_id: Uuid,
}

/// Otra contraseña temporal para quien olvidó la suya. Cierra sus sesiones.
#[utoipa::path(post, path = "/api/people/{id}/password", params(("id" = Uuid, Path)),
    request_body = Reset, responses(
    (status = OK, body = Temporary),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn reset_password(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Reset>,
) -> Result<Json<Temporary>, AppError> {
    let mut tx = pool.begin().await?;
    let name = member(&mut tx, &user, body.organization_id, id).await?;
    // Con la contraseña se entra en todo lo de esa persona: solo si todo es de empresas que dirige.
    let elsewhere: bool = sqlx::query_scalar(
        "SELECT is_platform_admin OR EXISTS (
             SELECT 1 FROM memberships m WHERE m.user_id = u.id AND NOT m.organization_id = ANY($2))
         FROM users u WHERE u.id = $1",
    )
    .bind(id)
    .bind(owned(&user)?)
    .fetch_one(&mut *tx)
    .await?;
    if elsewhere {
        return Err(AppError::Forbidden);
    }
    let password = new_password()?;
    let hash = {
        let password = password.clone();
        tokio::task::spawn_blocking(move || auth::hash_password(&password))
            .await
            .map_err(anyhow::Error::from)??
    };
    // Quien perdió el móvil vuelve a entrar así: la contraseña temporal quita también el segundo paso.
    sqlx::query(
        "UPDATE users SET password_hash = $2, must_change_password = true,
                totp_secret = NULL, totp_pending = NULL, totp_last_step = NULL
         WHERE id = $1",
    )
    .bind(id)
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::account(
        &mut tx,
        user.id,
        body.organization_id,
        AccountChange::PasswordReset,
        &name,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(Temporary { password }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(role: Role, location: Option<u128>, hears: bool) -> Access {
        Access {
            location_id: location.map(Uuid::from_u128),
            role,
            can_hear_recordings: hears,
        }
    }

    #[test]
    fn la_contraseña_temporal_se_puede_dictar_y_depende_del_azar() {
        let password = temporary_password([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 30]);
        assert_eq!(password, "abcd-efgh-jkmn-pqr9");
        assert_ne!(password, temporary_password([7; 16]));
        assert!(!temporary_password([8; 16]).contains(['l', 'o', '0', '1', 'i']));
    }

    #[test]
    fn solo_se_dan_permisos_que_tienen_sentido() {
        let own = [Uuid::from_u128(1), Uuid::from_u128(2)];
        let ok = [
            access(Role::Reception, Some(1), false),
            access(Role::Supervisor, Some(2), true),
        ];
        assert_eq!(check(&ok, &own), Ok(()));
        assert_eq!(check(&[access(Role::Marketing, None, false)], &own), Ok(()));
        assert_eq!(check(&[], &own), Ok(()));
        for wrong in [
            vec![access(Role::Owner, None, false)],
            vec![access(Role::Reception, None, false)],
            vec![access(Role::Marketing, None, true)],
            vec![access(Role::Reception, Some(3), false)],
            vec![
                access(Role::Reception, Some(1), false),
                access(Role::Supervisor, Some(1), false),
            ],
        ] {
            assert!(check(&wrong, &own).is_err(), "{wrong:?}");
        }
    }
}
