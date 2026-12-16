//! Reloj de la demo: no avanza solo, así cada ensayo da el mismo resultado.

use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use sqlx::PgConnection;

/// Avance máximo por paso: un día.
pub const MAX_STEP_SECONDS: i64 = 86_400;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("el avance debe estar entre 1 y {MAX_STEP_SECONDS} segundos")]
pub struct InvalidStep;

/// 16 de diciembre de 2026, 09:00 en Houston.
pub fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 16, 15, 0, 0).unwrap()
}

/// La hora de la demo, o la real si no hay demo.
pub async fn now(connection: &mut PgConnection) -> sqlx::Result<DateTime<Utc>> {
    sqlx::query_scalar("SELECT COALESCE((SELECT now FROM demo_clock), now())")
        .fetch_one(connection)
        .await
}

pub fn step(seconds: i64) -> Result<TimeDelta, InvalidStep> {
    if (1..=MAX_STEP_SECONDS).contains(&seconds) {
        Ok(TimeDelta::seconds(seconds))
    } else {
        Err(InvalidStep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avanza_los_segundos_pedidos() {
        assert_eq!(
            start() + step(120).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 16, 15, 2, 0).unwrap()
        );
    }

    #[test]
    fn acepta_los_limites() {
        assert!(step(1).is_ok());
        assert!(step(MAX_STEP_SECONDS).is_ok());
    }

    #[test]
    fn rechaza_cero_retroceder_y_pasarse() {
        for seconds in [0, -1, MAX_STEP_SECONDS + 1, i64::MAX, i64::MIN] {
            assert_eq!(step(seconds), Err(InvalidStep));
        }
    }
}
