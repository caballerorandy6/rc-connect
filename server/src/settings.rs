//! Ajustes de cada clínica: horario, días cerrados y menú del teléfono.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::Permission,
    auth::CurrentUser,
    clock,
    error::{AppError, ErrorBody},
    hours::{self, Week},
};

const MAX_CLOSED_DAYS: usize = 60;

#[derive(Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct OpenDay {
    /// De lunes (1) a domingo (7).
    #[schema(minimum = 1, maximum = 7)]
    weekday: i16,
    #[schema(value_type = String, example = "08:00")]
    opens: NaiveTime,
    #[schema(value_type = String, example = "18:00")]
    closes: NaiveTime,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct PhoneSettings {
    /// Los días que abre. Vacío: sin horario, siempre suena.
    days: Vec<OpenDay>,
    closed_days: BTreeSet<NaiveDate>,
    /// Ofrece «citas» y «facturación» antes de sonar.
    menu: bool,
    /// Graba las conversaciones. Quien llama oye antes un aviso.
    record: bool,
}

impl PhoneSettings {
    fn new(week: Week, menu: bool, record: bool) -> Self {
        Self {
            days: (1..)
                .zip(week.days)
                .filter_map(|(weekday, shift)| {
                    shift.map(|shift| OpenDay {
                        weekday,
                        opens: shift.opens,
                        closes: shift.closes,
                    })
                })
                .collect(),
            closed_days: week.closed,
            menu,
            record,
        }
    }

    /// Qué cambia de unos ajustes a otros.
    fn changes_to(&self, next: &Self) -> Vec<Changed> {
        let mut changed = Vec::new();
        if self.record != next.record {
            changed.push(if next.record {
                Changed::RecordOn
            } else {
                Changed::RecordOff
            });
        }
        if self.menu != next.menu {
            changed.push(if next.menu {
                Changed::MenuOn
            } else {
                Changed::MenuOff
            });
        }
        if self.days != next.days {
            changed.push(Changed::Hours);
        }
        if self.closed_days != next.closed_days {
            changed.push(Changed::ClosedDays);
        }
        changed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Changed {
    RecordOn,
    RecordOff,
    MenuOn,
    MenuOff,
    Hours,
    ClosedDays,
}

#[derive(Serialize, ToSchema)]
pub struct Clinic {
    id: Uuid,
    location: String,
    /// Vacío: esta clínica todavía no tiene un número en la centralita.
    number: Option<String>,
    open_now: bool,
    /// Cuándo vuelve a abrir, si está cerrada.
    opens_at: Option<DateTime<Utc>>,
    #[serde(flatten)]
    settings: PhoneSettings,
}

#[utoipa::path(get, path = "/api/clinics", responses(
    (status = OK, body = Vec<Clinic>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn clinics(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Clinic>>, AppError> {
    let scope = user.scope(Permission::ManageClinic)?;
    let mut connection = pool.acquire().await?;
    let now = clock::now(&mut connection).await?;
    let rows: Vec<(Uuid, String, bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT l.id, l.name, l.phone_menu, l.record_calls,
                (SELECT min(number) FROM phone_lines WHERE location_id = l.id)
         FROM locations l
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY l.organization_id, l.id",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&mut *connection)
    .await?;
    let mut clinics = Vec::with_capacity(rows.len());
    for (id, location, menu, record, number) in rows {
        let week = hours::load(&mut connection, id).await?;
        let opens_at = week.next_open(now);
        clinics.push(Clinic {
            id,
            location,
            number,
            open_now: opens_at == Some(now),
            opens_at: opens_at.filter(|at| *at != now),
            settings: PhoneSettings::new(week, menu, record),
        });
    }
    Ok(Json(clinics))
}

#[utoipa::path(put, path = "/api/clinics/{id}", params(("id" = Uuid, Path)),
    request_body = PhoneSettings, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_clinic(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(mut settings): Json<PhoneSettings>,
) -> Result<StatusCode, AppError> {
    user.scope(Permission::ManageClinic)?;
    settings.days.sort_by_key(|day| day.weekday);
    let days = &settings.days;
    let weekdays: BTreeSet<i16> = days.iter().map(|day| day.weekday).collect();
    if weekdays.len() != days.len() || !weekdays.iter().all(|day| (1..=7).contains(day)) {
        return Err(AppError::Invalid("cada día de la semana va una sola vez"));
    }
    if days.iter().any(|day| day.opens >= day.closes) {
        return Err(AppError::Invalid(
            "la hora de cierre va después de la de apertura",
        ));
    }
    if settings.closed_days.len() > MAX_CLOSED_DAYS {
        return Err(AppError::Invalid("hay demasiados días cerrados"));
    }

    let mut tx = pool.begin().await?;
    let (organization_id, menu, record): (Uuid, bool, bool) = sqlx::query_as(
        "SELECT organization_id, phone_menu, record_calls FROM locations WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    if user
        .roles_with(Permission::ManageClinic, organization_id, id)
        .is_empty()
    {
        return Err(AppError::NotFound);
    }
    let before = PhoneSettings::new(hours::load(&mut tx, id).await?, menu, record);
    // Guardar sin cambiar nada no es un cambio.
    let changed = before.changes_to(&settings);
    if changed.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }
    sqlx::query(
        "INSERT INTO settings_changes (organization_id, location_id, user_id, at, before, after, changed)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(organization_id)
    .bind(id)
    .bind(user.id)
    .bind(clock::now(&mut tx).await?)
    .bind(sqlx::types::Json(&before))
    .bind(sqlx::types::Json(&settings))
    .bind(sqlx::types::Json(&changed))
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE locations SET phone_menu = $2, record_calls = $3 WHERE id = $1")
        .bind(id)
        .bind(settings.menu)
        .bind(settings.record)
        .execute(&mut *tx)
        .await?;
    for table in ["opening_hours", "closed_days"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE location_id = $1"
        )))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    for day in days {
        sqlx::query(
            "INSERT INTO opening_hours (location_id, weekday, opens, closes) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(day.weekday)
        .bind(day.opens)
        .bind(day.closes)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("INSERT INTO closed_days (location_id, day) SELECT $1, unnest($2::date[])")
        .bind(id)
        .bind(settings.closed_days.into_iter().collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
