//! Anota lo que no deja otro rastro: entradas, fichas abiertas, cuotas e importaciones.

use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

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
    .execute(tx)
    .await?;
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
