//! Anota lo que no deja otro rastro: entradas, listas y fichas vistas, cuotas e importaciones.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::alerts;

/// Una línea en cada empresa de esa persona.
pub async fn signed_in(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO access_log (organization_id, user_id, at, kind)
         SELECT DISTINCT m.organization_id, m.user_id,
                COALESCE((SELECT now FROM demo_clock), now()), 'sign_in'
         FROM memberships m WHERE m.user_id = $1",
    )
    .bind(user_id)
    .execute(tx)
    .await?;
    Ok(())
}

/// Contraseña incorrecta en la cuenta de alguien. Con un correo desconocido no anota nada.
pub async fn rejected(tx: &mut PgConnection, user_id: Option<Uuid>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO access_log (organization_id, user_id, at, kind)
         SELECT DISTINCT m.organization_id, m.user_id,
                COALESCE((SELECT now FROM demo_clock), now()), 'rejected'
         FROM memberships m WHERE m.user_id = $1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    if let Some(user_id) = user_id {
        alerts::wrong_password(tx, user_id).await;
    }
    Ok(())
}

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum List {
    Contacts,
    Calls,
    Faxes,
    Appointments,
}

/// Una lista entera. Como con las fichas, en media hora cuenta una vez.
pub async fn listed(
    tx: &mut PgConnection,
    user_id: Uuid,
    organizations: &[Uuid],
    list: List,
) -> sqlx::Result<()> {
    sqlx::query(
        "WITH clock AS (SELECT COALESCE((SELECT now FROM demo_clock), now()) AS now)
         INSERT INTO access_log (organization_id, user_id, at, kind, detail)
         SELECT DISTINCT o.id, $1, clock.now, 'list', $3
         FROM unnest($2::uuid[]) AS o (id), clock
         WHERE NOT EXISTS (
             SELECT 1 FROM access_log a
             WHERE a.kind = 'list' AND a.user_id = $1 AND a.organization_id = o.id
               AND a.detail = $3 AND a.at > clock.now - interval '30 minutes')",
    )
    .bind(user_id)
    .bind(organizations)
    .bind(json!({ "list": list }))
    .execute(tx)
    .await?;
    Ok(())
}

/// La pantalla vuelve a pedir la ficha mientras está abierta: en media hora cuenta una vez.
pub async fn viewed(tx: &mut PgConnection, user_id: Uuid, contact_id: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "WITH clock AS (SELECT COALESCE((SELECT now FROM demo_clock), now()) AS now)
         INSERT INTO access_log (organization_id, location_id, contact_id, user_id, at, kind)
         SELECT c.organization_id, c.location_id, c.id, $1, clock.now, 'view'
         FROM contacts c, clock
         WHERE c.id = $2 AND NOT EXISTS (
             SELECT 1 FROM access_log a
             WHERE a.kind = 'view' AND a.user_id = $1 AND a.contact_id = $2
               AND a.at > clock.now - interval '30 minutes')",
    )
    .bind(user_id)
    .bind(contact_id)
    .execute(&mut *tx)
    .await?;
    alerts::opened_record(tx, user_id).await;
    Ok(())
}

/// Las cuotas de hoy y propuesta, en centavos.
pub type Costs = (Option<i64>, Option<i64>);

pub async fn cost_changed(
    tx: &mut PgConnection,
    user_id: Uuid,
    location_id: Uuid,
    before: Costs,
    after: Costs,
) -> sqlx::Result<()> {
    if before == after {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO access_log (organization_id, location_id, user_id, at, kind, detail)
         SELECT l.organization_id, l.id, $1, COALESCE((SELECT now FROM demo_clock), now()), 'cost', $3
         FROM locations l WHERE l.id = $2",
    )
    .bind(user_id)
    .bind(location_id)
    .bind(json!({ "before": before, "after": after }))
    .execute(tx)
    .await?;
    Ok(())
}

/// Los movimientos nuevos de una clínica.
pub async fn imported(
    tx: &mut PgConnection,
    user_id: Uuid,
    location_id: Uuid,
    added: i32,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO access_log (organization_id, location_id, user_id, at, kind, detail)
         SELECT l.organization_id, l.id, $1, COALESCE((SELECT now FROM demo_clock), now()), 'import', $3
         FROM locations l WHERE l.id = $2",
    )
    .bind(user_id)
    .bind(location_id)
    .bind(json!({ "added": added }))
    .execute(tx)
    .await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountChange {
    Created,
    /// Otros permisos.
    Access,
    /// Ya no tiene acceso a la empresa.
    Removed,
    /// Dirección le dio otra contraseña temporal.
    PasswordReset,
    /// Cambió la suya.
    Password,
    /// Activó la verificación en dos pasos.
    TwoStepOn,
    /// La quitó.
    TwoStepOff,
}

/// Lo que pasa con la cuenta de alguien. Va con su nombre: la cuenta puede dejar de existir.
pub async fn account(
    tx: &mut PgConnection,
    user_id: Uuid,
    organization_id: Uuid,
    change: AccountChange,
    about: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO access_log (organization_id, user_id, at, kind, detail)
         VALUES ($1, $2, COALESCE((SELECT now FROM demo_clock), now()), 'account', $3)",
    )
    .bind(organization_id)
    .bind(user_id)
    .bind(json!({ "change": change, "about": about }))
    .execute(tx)
    .await?;
    Ok(())
}
