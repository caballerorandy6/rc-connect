//! Cuándo está abierta cada clínica, en su hora local.

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use sqlx::PgConnection;
use uuid::Uuid;

/// Hasta cuándo se mira para encontrar la próxima apertura, y cuánto horario recibe la centralita.
pub const DAYS_AHEAD: u64 = 60;

/// Las citas se proponen en cuartos de hora.
const SLOT_SECONDS: i64 = 15 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    pub opens: NaiveTime,
    pub closes: NaiveTime,
}

#[derive(Clone, Debug)]
pub struct Week {
    pub timezone: Tz,
    /// De lunes a domingo. Todos vacíos: no hay horario y siempre está abierta.
    pub days: [Option<Shift>; 7],
    pub closed: BTreeSet<NaiveDate>,
}

pub type Span = (DateTime<Utc>, DateTime<Utc>);

impl Week {
    fn instant(&self, day: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
        let local = day.and_time(time);
        self.timezone
            .from_local_datetime(&local)
            .earliest()
            // Esa hora no existe la noche en que se adelanta el reloj: vale la siguiente.
            .or_else(|| {
                let later = local + TimeDelta::hours(1);
                self.timezone.from_local_datetime(&later).earliest()
            })
            .map_or_else(|| local.and_utc(), |at| at.to_utc())
    }

    fn on(&self, day: NaiveDate) -> Option<Span> {
        let shift = self.days[day.weekday().num_days_from_monday() as usize]?;
        (!self.closed.contains(&day)).then(|| {
            (
                self.instant(day, shift.opens),
                self.instant(day, shift.closes),
            )
        })
    }

    /// Los ratos en que está abierta desde ese día. Vacío si no hay horario: siempre lo está.
    pub fn spans(&self, from: DateTime<Utc>) -> Vec<Span> {
        let today = from.with_timezone(&self.timezone).date_naive();
        (0..DAYS_AHEAD)
            .filter_map(|days| self.on(today.checked_add_days(Days::new(days))?))
            .filter(|(_, closes)| *closes > from)
            .collect()
    }

    pub fn always_open(&self) -> bool {
        self.days.iter().all(Option::is_none)
    }

    pub fn is_open(&self, at: DateTime<Utc>) -> bool {
        self.next_open(at) == Some(at)
    }

    /// Ese mismo instante si está abierta; si no, cuándo abre. Nada si no abre en los próximos días.
    pub fn next_open(&self, at: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if self.always_open() {
            return Some(at);
        }
        self.spans(at).first().map(|(opens, _)| at.max(*opens))
    }

    /// La hora que se propone para una cita nueva: el siguiente cuarto de hora con la clínica abierta.
    /// Si ya cerró, la apertura del siguiente día que abre. Sin horario, el siguiente cuarto de hora.
    pub fn next_slot(&self, from: DateTime<Utc>) -> DateTime<Utc> {
        let quarter = (from.timestamp().div_euclid(SLOT_SECONDS) + 1) * SLOT_SECONDS;
        let slot = DateTime::from_timestamp(quarter, 0).unwrap_or(from);
        self.next_open(slot).unwrap_or(slot)
    }
}

pub async fn load(connection: &mut PgConnection, location_id: Uuid) -> anyhow::Result<Week> {
    let timezone: String = sqlx::query_scalar(
        "SELECT o.timezone FROM locations l JOIN organizations o ON o.id = l.organization_id WHERE l.id = $1",
    )
    .bind(location_id)
    .fetch_one(&mut *connection)
    .await?;
    let rows: Vec<(i16, NaiveTime, NaiveTime)> =
        sqlx::query_as("SELECT weekday, opens, closes FROM opening_hours WHERE location_id = $1")
            .bind(location_id)
            .fetch_all(&mut *connection)
            .await?;
    let closed: Vec<NaiveDate> =
        sqlx::query_scalar("SELECT day FROM closed_days WHERE location_id = $1")
            .bind(location_id)
            .fetch_all(connection)
            .await?;
    let mut days = [None; 7];
    for (weekday, opens, closes) in rows {
        days[weekday as usize - 1] = Some(Shift { opens, closes });
    }
    Ok(Week {
        timezone: timezone.parse().map_err(anyhow::Error::msg)?,
        days,
        closed: closed.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(hour: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hour, 0, 0).unwrap()
    }

    /// Una hora de Houston.
    fn at(month: u32, day: u32, hour: u32) -> DateTime<Utc> {
        chrono_tz::America::Chicago
            .with_ymd_and_hms(2026, month, day, hour, 0, 0)
            .unwrap()
            .to_utc()
    }

    /// De lunes a viernes de 8 a 18, y el sábado hasta las 13.
    fn week() -> Week {
        let weekday = Some(Shift {
            opens: time(8),
            closes: time(18),
        });
        let saturday = Some(Shift {
            opens: time(8),
            closes: time(13),
        });
        Week {
            timezone: chrono_tz::America::Chicago,
            days: [weekday, weekday, weekday, weekday, weekday, saturday, None],
            closed: BTreeSet::from([NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()]),
        }
    }

    #[test]
    fn abre_y_cierra_a_su_hora() {
        let week = week();
        // El 16 de diciembre de 2026 es miércoles.
        for (hour, open) in [(7, false), (8, true), (17, true), (18, false)] {
            assert_eq!(week.is_open(at(12, 16, hour)), open, "{hour}");
        }
        assert!(week.is_open(at(12, 19, 12)));
        assert!(!week.is_open(at(12, 19, 13)));
    }

    #[test]
    fn dice_cuando_vuelve_a_abrir() {
        let week = week();
        for (from, opens) in [
            (at(12, 16, 10), at(12, 16, 10)),
            (at(12, 16, 6), at(12, 16, 8)),
            (at(12, 16, 20), at(12, 17, 8)),
            // Del sábado por la tarde al lunes.
            (at(12, 19, 15), at(12, 21, 8)),
            // El jueves por la noche, con el viernes festivo, hasta el sábado.
            (at(12, 24, 20), at(12, 26, 8)),
        ] {
            assert_eq!(week.next_open(from), Some(opens), "{from}");
        }
    }

    #[test]
    fn propone_el_siguiente_cuarto_de_hora_con_la_clinica_abierta() {
        let week = week();
        let minute = |month, day, hour, minute| at(month, day, hour) + TimeDelta::minutes(minute);
        for (from, slot) in [
            // A las 12:14 se propone las 12:15, no las 09:00 que ya pasaron.
            (minute(12, 16, 12, 14), minute(12, 16, 12, 15)),
            // En punto, el cuarto siguiente: la hora de ahora ya no sirve.
            (minute(12, 16, 12, 15), minute(12, 16, 12, 30)),
            (minute(12, 16, 12, 46), at(12, 16, 13)),
            // Antes de abrir, a primera hora.
            (at(12, 16, 6), at(12, 16, 8)),
            // El último cuarto del día ya es la hora de cerrar: al día siguiente.
            (minute(12, 16, 17, 50), at(12, 17, 8)),
            // Del sábado por la tarde al lunes, y con festivo por medio al sábado.
            (at(12, 19, 15), at(12, 21, 8)),
            (at(12, 24, 20), at(12, 26, 8)),
        ] {
            assert_eq!(week.next_slot(from), slot, "{from}");
        }
        let always = Week {
            days: [None; 7],
            ..week
        };
        assert_eq!(
            always.next_slot(minute(12, 20, 3, 1)),
            minute(12, 20, 3, 15)
        );
    }

    #[test]
    fn sin_horario_siempre_esta_abierta() {
        let week = Week {
            days: [None; 7],
            ..week()
        };
        assert!(week.is_open(at(12, 20, 3)));
        assert!(week.spans(at(12, 20, 3)).is_empty());
    }

    #[test]
    fn el_cambio_de_hora_no_mueve_la_apertura() {
        // El 1 de noviembre de 2026 se atrasa el reloj: de lunes a lunes hay una hora más.
        let week = week();
        let before = week.next_open(at(10, 26, 5)).unwrap();
        let after = week.next_open(at(11, 2, 5)).unwrap();
        assert_eq!(after - before, TimeDelta::days(7) + TimeDelta::hours(1));
        // Una hora que no existe no rompe nada.
        let night = Week {
            days: [Some(Shift {
                opens: NaiveTime::from_hms_opt(2, 30, 0).unwrap(),
                closes: time(9),
            }); 7],
            ..week
        };
        let (opens, closes) = night
            .on(NaiveDate::from_ymd_opt(2027, 3, 14).unwrap())
            .unwrap();
        assert!(opens < closes);
    }
}
