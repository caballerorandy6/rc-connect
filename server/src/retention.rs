//! Cuánto tiempo guarda cada empresa sus llamadas y sus mensajes, y el borrado de lo que pasa del plazo.
//! Apagado de fábrica. Las fichas, las citas, los pagos, los faxes, las llamadas al 911 y los registros
//! de Actividad que hay que conservar no se borran nunca.

use std::{collections::BTreeSet, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::Permission,
    auth::CurrentUser,
    clock,
    error::{AppError, ErrorBody},
    monitoring, reports,
};

/// Los plazos que se pueden elegir, en años.
const YEARS: [i16; 5] = [1, 2, 3, 5, 7];
/// Cuántas filas se borran de una vez.
const BATCH: i64 = 200;
/// El respiro entre dos tandas, para que las llamadas en curso no esperen.
const PAUSE: Duration = Duration::from_millis(50);
/// Cada cuánto se mira si a alguna empresa le toca.
const CHECK: Duration = Duration::from_secs(15 * 60);

/// El día de cada empresa empieza a las dos de la madrugada: a esa hora se borra.
macro_rules! today {
    () => {
        "((now() AT TIME ZONE timezone) - interval '2 hours')::date"
    };
}

/// Las llamadas recibidas de la empresa $1 que pasaron de $2 años, con la hora de verdad.
///
/// Las que se sumaron a una misma tarea van juntas: borrar una se lleva la tarea de las otras. Si una
/// sigue en curso, dentro del plazo o por devolver, o es del 911, se quedan todas.
macro_rules! expired_calls {
    () => {
        "k.organization_id = $1
         AND k.ended_at - COALESCE((SELECT v.shift FROM voice_calls v WHERE v.call_id = k.id), interval '0')
             < now() - make_interval(years => $2)
         AND NOT EXISTS (
             WITH RECURSIVE family (id) AS (
                 SELECT k.id
                 UNION
                 SELECT CASE WHEN t.call_id = f.id THEN t.part_of ELSE t.call_id END
                 FROM family f JOIN tasks t ON t.call_id = f.id AND t.part_of IS NOT NULL OR t.part_of = f.id)
             SELECT 1 FROM family f
             JOIN calls x ON x.id = f.id
             LEFT JOIN voice_calls v ON v.call_id = x.id
             LEFT JOIN tasks t ON t.call_id = x.id
             WHERE x.ended_at IS NULL
                OR x.ended_at - COALESCE(v.shift, interval '0') >= now() - make_interval(years => $2)
                OR t.status = 'open'
                OR EXISTS (SELECT 1 FROM emergency_calls e WHERE e.voice_id = v.voice_id))"
    };
}

/// Lo mismo con las llamadas que hizo el equipo.
macro_rules! expired_outbound {
    () => {
        "o.organization_id = $1
         AND o.ended_at - o.shift < now() - make_interval(years => $2)
         AND NOT EXISTS (SELECT 1 FROM emergency_calls e WHERE e.voice_id = o.voice_id)"
    };
}

macro_rules! expired_texts {
    () => {
        "m.organization_id = $1 AND m.at - m.shift < now() - make_interval(years => $2)"
    };
}

/// Cuántos años se guarda cada cosa. Vacío: no se borra.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    IntoParams,
    sqlx::FromRow,
)]
#[into_params(parameter_in = Query)]
pub struct Periods {
    /// 1, 2, 3, 5 o 7.
    pub calls_years: Option<i16>,
    /// 1, 2, 3, 5 o 7.
    pub texts_years: Option<i16>,
}

impl Periods {
    fn check(self) -> Result<Self, AppError> {
        let valid = |years: Option<i16>| years.is_none_or(|years| YEARS.contains(&years));
        if valid(self.calls_years) && valid(self.texts_years) {
            Ok(self)
        } else {
            Err(AppError::Invalid("el plazo es de 1, 2, 3, 5 o 7 años"))
        }
    }
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Retention {
    organization_id: Uuid,
    organization: String,
    #[serde(flatten)]
    #[sqlx(flatten)]
    periods: Periods,
}

/// Lo que ya pasa de esos plazos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
pub struct Expired {
    /// Recibidas y hechas.
    pub calls: i64,
    pub texts: i64,
}

impl Expired {
    fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// Es de toda la empresa: lo decide su dirección.
fn directs(user: &CurrentUser, organization_id: Uuid) -> Result<(), AppError> {
    let directs = user.grants.iter().any(|grant| {
        grant.organization_id == organization_id
            && grant.location_id.is_none()
            && grant.allows(Permission::ManageModules)
    });
    directs.then_some(()).ok_or(AppError::Forbidden)
}

/// Los plazos de cada empresa que dirige esta persona.
#[utoipa::path(get, path = "/api/retention", responses(
    (status = OK, body = Vec<Retention>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn retention(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Retention>>, AppError> {
    let scope = user.scope(Permission::ManageModules)?;
    let rows = sqlx::query_as(
        "SELECT id AS organization_id, name AS organization,
                keep_calls_years AS calls_years, keep_texts_years AS texts_years
         FROM organizations WHERE id = ANY($1) ORDER BY id",
    )
    .bind(scope.organizations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(rows))
}

/// Cuántas llamadas y mensajes se borrarían ya con esos plazos. No cambia nada.
#[utoipa::path(get, path = "/api/retention/{id}/preview", params(("id" = Uuid, Path), Periods), responses(
    (status = OK, body = Expired),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn preview(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(periods): Query<Periods>,
) -> Result<Json<Expired>, AppError> {
    directs(&user, id)?;
    let periods = periods.check()?;
    let mut connection = pool.acquire().await?;
    Ok(Json(expired(&mut connection, id, periods).await?))
}

async fn expired(
    connection: &mut PgConnection,
    organization_id: Uuid,
    periods: Periods,
) -> sqlx::Result<Expired> {
    let mut found = Expired::default();
    if let Some(years) = periods.calls_years {
        found.calls = sqlx::query_scalar(concat!(
            "SELECT (SELECT count(*) FROM calls k WHERE ",
            expired_calls!(),
            ") + (SELECT count(*) FROM outbound_calls o WHERE ",
            expired_outbound!(),
            ")"
        ))
        .bind(organization_id)
        .bind(i32::from(years))
        .fetch_one(&mut *connection)
        .await?;
    }
    if let Some(years) = periods.texts_years {
        found.texts = sqlx::query_scalar(concat!(
            "SELECT count(*) FROM messages m WHERE ",
            expired_texts!()
        ))
        .bind(organization_id)
        .bind(i32::from(years))
        .fetch_one(&mut *connection)
        .await?;
    }
    Ok(found)
}

/// Guarda los plazos. No borra nada en el momento: lo que ya pase de ellos se va la madrugada siguiente.
#[utoipa::path(put, path = "/api/retention/{id}", params(("id" = Uuid, Path)), request_body = Periods, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_retention(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(periods): Json<Periods>,
) -> Result<StatusCode, AppError> {
    directs(&user, id)?;
    let periods = periods.check()?;
    let mut tx = pool.begin().await?;
    let before: Periods = sqlx::query_as(
        "SELECT keep_calls_years AS calls_years, keep_texts_years AS texts_years
         FROM organizations WHERE id = $1 FOR NO KEY UPDATE",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    // Guardar sin cambiar nada no es un cambio.
    if before == periods {
        return Ok(StatusCode::NO_CONTENT);
    }
    sqlx::query(concat!(
        "UPDATE organizations SET keep_calls_years = $2, keep_texts_years = $3, purged_on = ",
        today!(),
        " WHERE id = $1"
    ))
    .bind(id)
    .bind(periods.calls_years)
    .bind(periods.texts_years)
    .execute(&mut *tx)
    .await?;
    let now = clock::now(&mut tx).await?;
    sqlx::query(
        "INSERT INTO access_log (organization_id, user_id, at, kind, detail)
         VALUES ($1, $2, $3, 'retention', $4)",
    )
    .bind(id)
    .bind(user.id)
    .bind(now)
    .bind(json!({ "before": before, "after": periods }))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// De qué clínica y de qué semana del informe es lo que se va a borrar.
type Found = (Uuid, NaiveDate);

/// Antes de borrar nada de una semana se guarda su informe.
async fn keep_figures(tx: &mut PgConnection, found: BTreeSet<Found>) -> sqlx::Result<()> {
    for (location_id, monday) in found {
        reports::keep(tx, location_id, monday).await?;
    }
    Ok(())
}

async fn delete_calls(tx: &mut PgConnection, organization: Uuid, years: i32) -> sqlx::Result<i64> {
    // La que alguien esté corrigiendo ahora mismo se deja para otro día.
    let rows: Vec<(Uuid, Uuid, NaiveDate)> = sqlx::query_as(concat!(
        "SELECT k.id, k.location_id, date_trunc('week', k.started_at AT TIME ZONE 'America/Chicago')::date
         FROM calls k WHERE ",
        expired_calls!(),
        " LIMIT $3 FOR UPDATE OF k SKIP LOCKED"
    ))
    .bind(organization)
    .bind(years)
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|(id, ..)| *id).collect();
    // Con sus tareas ya bloqueadas se mira otra vez: una corrección pudo reabrir alguna entre medias.
    sqlx::query("SELECT 1 FROM tasks WHERE call_id = ANY($1) OR part_of = ANY($1) FOR UPDATE")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT k.id FROM calls k WHERE k.id = ANY($3) AND ",
        expired_calls!()
    ))
    .bind(organization)
    .bind(years)
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;
    let weeks = rows.iter().filter(|(id, ..)| ids.contains(id));
    keep_figures(tx, weeks.map(|(_, place, week)| (*place, *week)).collect()).await?;
    sqlx::query(
        "UPDATE contacts c SET first_called_on = LEAST(c.first_called_on, f.day)
         FROM (SELECT contact_id, min(started_at AT TIME ZONE 'America/Chicago')::date AS day
               FROM calls WHERE id = ANY($1) AND contact_id IS NOT NULL GROUP BY contact_id) f
         WHERE c.id = f.contact_id",
    )
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE appointments SET call_deleted = true WHERE call_id = ANY($1)")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    // Los tramos, las etiquetas y lo demás de la llamada se van con ella. Su audio, si quedara, lo borra
    // el repaso de los audios por no ser ya de ninguna llamada.
    let deleted = sqlx::query("DELETE FROM calls WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    Ok(deleted.rows_affected() as i64)
}

async fn delete_outbound(
    tx: &mut PgConnection,
    organization: Uuid,
    years: i32,
) -> sqlx::Result<i64> {
    let rows: Vec<(Uuid, Uuid, NaiveDate)> = sqlx::query_as(concat!(
        "SELECT o.id, o.location_id, date_trunc('week', o.started_at AT TIME ZONE 'America/Chicago')::date
         FROM outbound_calls o WHERE ",
        expired_outbound!(),
        " LIMIT $3 FOR UPDATE OF o SKIP LOCKED"
    ))
    .bind(organization)
    .bind(years)
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|(id, ..)| *id).collect();
    keep_figures(
        tx,
        rows.iter()
            .map(|(_, place, week)| (*place, *week))
            .collect(),
    )
    .await?;
    let deleted = sqlx::query("DELETE FROM outbound_calls WHERE id = ANY($1)")
        .bind(ids)
        .execute(&mut *tx)
        .await?;
    Ok(deleted.rows_affected() as i64)
}

/// Que alguien no quiera mensajes está en su ficha, no en el mensaje con el que lo pidió.
async fn delete_texts(tx: &mut PgConnection, organization: Uuid, years: i32) -> sqlx::Result<i64> {
    let rows: Vec<(i64, Uuid, NaiveDate)> = sqlx::query_as(concat!(
        "SELECT m.id, m.location_id, date_trunc('week', m.at AT TIME ZONE 'America/Chicago')::date
         FROM messages m WHERE ",
        expired_texts!(),
        " LIMIT $3 FOR UPDATE OF m SKIP LOCKED"
    ))
    .bind(organization)
    .bind(years)
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|(id, ..)| *id).collect();
    keep_figures(
        tx,
        rows.iter()
            .map(|(_, place, week)| (*place, *week))
            .collect(),
    )
    .await?;
    let deleted = sqlx::query("DELETE FROM messages WHERE id = ANY($1)")
        .bind(ids)
        .execute(&mut *tx)
        .await?;
    Ok(deleted.rows_affected() as i64)
}

/// Una tanda de una empresa: guarda las cifras, borra y lo anota, todo o nada.
pub async fn batch(tx: &mut PgConnection, organization_id: Uuid) -> sqlx::Result<Expired> {
    // Los plazos se leen en cada tanda: si dirección los quita a mitad, no se borra nada más.
    let periods: Periods = sqlx::query_as(
        "SELECT keep_calls_years AS calls_years, keep_texts_years AS texts_years
         FROM organizations WHERE id = $1 FOR SHARE",
    )
    .bind(organization_id)
    .fetch_one(&mut *tx)
    .await?;
    let mut deleted = Expired::default();
    if let Some(years) = periods.calls_years {
        deleted.calls = delete_calls(tx, organization_id, years.into()).await?
            + delete_outbound(tx, organization_id, years.into()).await?;
    }
    if let Some(years) = periods.texts_years {
        deleted.texts = delete_texts(tx, organization_id, years.into()).await?;
    }
    if !deleted.is_empty() {
        let now = clock::now(tx).await?;
        sqlx::query(concat!(
            "INSERT INTO purges (organization_id, day, at, calls, texts)
             SELECT id, ",
            today!(),
            ", $2, $3, $4 FROM organizations WHERE id = $1"
        ))
        .bind(organization_id)
        .bind(now)
        .bind(deleted.calls)
        .bind(deleted.texts)
        .execute(&mut *tx)
        .await?;
    }
    Ok(deleted)
}

/// Borra todo lo que pasa del plazo en una empresa y apunta que hoy ya se repasó.
async fn purge(pool: &PgPool, organization_id: Uuid) -> sqlx::Result<()> {
    loop {
        let mut tx = pool.begin().await?;
        let deleted = batch(&mut tx, organization_id).await?;
        tx.commit().await?;
        if deleted.is_empty() {
            break;
        }
        tokio::time::sleep(PAUSE).await;
    }
    sqlx::query(concat!(
        "UPDATE organizations SET purged_on = ",
        today!(),
        " WHERE id = $1"
    ))
    .bind(organization_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Repasa las empresas con plazo a las que hoy todavía no les ha tocado.
pub async fn purge_due(pool: &PgPool) -> sqlx::Result<()> {
    let due: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT id FROM organizations
         WHERE (keep_calls_years IS NOT NULL OR keep_texts_years IS NOT NULL)
           AND purged_on IS DISTINCT FROM ",
        today!(),
        " ORDER BY id"
    ))
    .fetch_all(pool)
    .await?;
    for organization_id in due {
        // El fallo de una empresa no deja sin repasar a las demás.
        if let Err(error) = purge(pool, organization_id).await {
            tracing::error!(?error, "no se pudo borrar lo que pasa del plazo");
            monitoring::report("borrado", &monitoring::name_of_database(&error));
        }
    }
    Ok(())
}

/// Una vez al día, mientras el servidor esté en marcha.
pub async fn follow(pool: PgPool) {
    loop {
        if let Err(error) = purge_due(&pool).await {
            tracing::warn!(?error, "no se pudo mirar qué empresas tienen plazo");
            monitoring::report("borrado", &monitoring::name_of_database(&error));
        }
        tokio::time::sleep(CHECK).await;
    }
}
