//! Las citas de cada clínica: una agenda por clínica, con quién la atiende anotado en cada cita.
//! Aquí están las reglas; quién puede ver y cambiar cada cita lo decide quien llama a estas funciones.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, types::Json as Jsonb};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::Permission,
    audit,
    auth::CurrentUser,
    clock,
    error::{AppError, ErrorBody},
    hours, inbox,
    reports::{self, Tag},
};

/// La más corta y la más larga que se puede apuntar, en minutos. Siempre de cinco en cinco.
pub const MIN_MINUTES: i32 = 5;
pub const MAX_MINUTES: i32 = 480;
const MAX_PROVIDER: usize = 80;
/// Lo que dura una cita guardada desde la bandeja, que solo pide el día y la hora.
pub const DEFAULT_MINUTES: i32 = 30;
const MAX_REASON: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Status {
    /// Pendiente.
    Booked,
    /// Vino.
    Attended,
    /// No vino.
    Missed,
    Cancelled,
}

/// Qué se hizo con una cita. Sin el motivo: es del paciente y ya está en la cita.
#[derive(Serialize, Deserialize, ToSchema)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Log {
    Booked {
        starts_at: DateTime<Utc>,
        minutes: i32,
        /// La llamada de la que salió. Vacío: sin llamada.
        call_id: Option<Uuid>,
    },
    /// La movió o cambió sus datos.
    Changed {
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        minutes: i32,
        /// Cambió con quién.
        provider: bool,
        /// Cambió el motivo.
        reason: bool,
    },
    Status {
        from: Status,
        to: Status,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Day,
    /// De lunes a domingo.
    Week,
}

/// Una cita lista para guardar.
#[derive(Debug, PartialEq, Eq)]
pub struct Draft {
    pub starts_at: DateTime<Utc>,
    pub minutes: i32,
    /// Con quién: el médico o la persona que la atiende. Puede ir vacío.
    pub provider: String,
    /// Un motivo corto. Puede ir vacío.
    pub reason: String,
}

impl Draft {
    pub fn check(
        starts_at: DateTime<Utc>,
        minutes: i32,
        provider: &str,
        reason: &str,
        now: DateTime<Utc>,
    ) -> Result<Self, &'static str> {
        if !(MIN_MINUTES..=MAX_MINUTES).contains(&minutes) || minutes % 5 != 0 {
            return Err("la duración va de 5 minutos a 8 horas, de cinco en cinco");
        }
        // Un día hacia atrás deja apuntar la que se dio esta mañana y no se anotó.
        if starts_at < now - TimeDelta::days(1) {
            return Err("esa hora ya pasó");
        }
        if starts_at > now + TimeDelta::days(365) {
            return Err("solo se agenda hasta dentro de un año");
        }
        let provider = provider.trim();
        let reason = reason.trim();
        if provider.chars().count() > MAX_PROVIDER {
            return Err("el nombre de con quién es demasiado largo");
        }
        if reason.chars().count() > MAX_REASON {
            return Err("el motivo es demasiado largo");
        }
        Ok(Self {
            starts_at,
            minutes,
            provider: provider.to_owned(),
            reason: reason.to_owned(),
        })
    }
}

/// Si una cita puede pasar de un estado a otro.
pub fn change(
    from: Status,
    to: Status,
    starts_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<(), &'static str> {
    if from == to {
        return Err("la cita ya está así");
    }
    if matches!(to, Status::Attended | Status::Missed) && starts_at > now {
        return Err("todavía no es la hora de la cita");
    }
    if from == Status::Attended && to == Status::Cancelled {
        return Err("no se cancela una cita a la que ya vino");
    }
    Ok(())
}

/// Solo una cita pendiente cambia de día: las demás ya pasaron o no van a pasar.
pub fn can_move(status: Status) -> bool {
    status == Status::Booked
}

/// Si comparten algún minuto. Una que empieza justo al acabar la otra no la pisa.
pub fn overlaps(a: (DateTime<Utc>, i32), b: (DateTime<Utc>, i32)) -> bool {
    let end = |(starts, minutes): (DateTime<Utc>, i32)| starts + TimeDelta::minutes(minutes.into());
    a.0 < end(b) && b.0 < end(a)
}

/// La medianoche de ese día en la hora de la clínica.
fn midnight(day: NaiveDate, timezone: Tz) -> DateTime<Utc> {
    let local = day.and_time(NaiveTime::MIN);
    timezone
        .from_local_datetime(&local)
        .earliest()
        // Donde el reloj se adelanta a medianoche, el día empieza a la una.
        .or_else(|| {
            timezone
                .from_local_datetime(&(local + TimeDelta::hours(1)))
                .earliest()
        })
        .map_or_else(|| local.and_utc(), |at| at.to_utc())
}

/// Desde cuándo y hasta cuándo se mira la agenda: un día, o la semana de lunes a lunes que lo contiene.
pub fn window(view: View, day: NaiveDate, timezone: Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    let (first, days) = match view {
        View::Day => (day, 1),
        View::Week => (
            day - Days::new(day.weekday().num_days_from_monday().into()),
            7,
        ),
    };
    (
        midnight(first, timezone),
        midnight(first + Days::new(days), timezone),
    )
}

// ---- Lo que usa la pantalla ----

/// Una cita, con el paciente y quién la agendó.
#[derive(Clone, Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Appointment {
    pub id: Uuid,
    pub location_id: Uuid,
    pub contact_id: Uuid,
    pub contact: String,
    pub phone: String,
    pub starts_at: DateTime<Utc>,
    pub minutes: i32,
    /// Con quién. Vacío: no se dijo.
    pub provider: String,
    pub reason: String,
    pub status: Status,
    /// La llamada de la que salió. Vacío: se agendó sin llamada.
    pub call_id: Option<Uuid>,
    /// Quién la agendó. Vacío: la trajo la aplicación de la bandeja.
    pub booked_by: Option<String>,
    pub booked_at: DateTime<Utc>,
}

/// Una clínica de esta persona con la agenda encendida.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AgendaClinic {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Agenda {
    /// La hora de ahora. En la demo es la de su reloj, no la del equipo.
    now: DateTime<Utc>,
    /// Desde y hasta cuándo, en la hora de la clínica.
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    timezone: String,
    /// En orden de hora. Las canceladas también: la pantalla las muestra apagadas.
    appointments: Vec<Appointment>,
    /// Con quién se ha citado últimamente en esta clínica, para no escribirlo cada vez.
    providers: Vec<String>,
    /// La hora que se propone para una cita nueva: el siguiente cuarto de hora con la clínica abierta,
    /// contando desde ahora o, si lo que se mira es más adelante, desde su primer día.
    suggested_start: DateTime<Utc>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AgendaQuery {
    #[param(inline)]
    view: View,
    /// Un día cualquiera de lo que se quiere ver, en la hora de la clínica.
    day: NaiveDate,
}

#[derive(Deserialize, ToSchema)]
pub struct NewAppointment {
    contact_id: Uuid,
    starts_at: DateTime<Utc>,
    minutes: i32,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    reason: String,
    /// La llamada de la que sale, si sale de una. Tiene que ser de la misma clínica.
    #[serde(default)]
    call_id: Option<Uuid>,
    /// Ya se avisó de que ese paciente tiene otra cita pendiente a esa misma hora, y se guarda igual.
    #[serde(default)]
    duplicate_ok: bool,
}

/// Lo que se puede cambiar de una cita pendiente.
#[derive(Deserialize, ToSchema)]
pub struct AppointmentChange {
    starts_at: DateTime<Utc>,
    minutes: i32,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize, ToSchema)]
pub struct StatusChange {
    #[schema(inline)]
    status: Status,
}

/// La cita guardada, y las del mismo médico que pisa. Pisar no impide guardarla: solo se avisa.
#[derive(Serialize, ToSchema)]
pub struct Saved {
    appointment: Appointment,
    conflicts: Vec<Appointment>,
}

const SELECT: &str =
    "SELECT a.id, a.location_id, a.contact_id, c.name AS contact, c.phone, a.starts_at,
        a.minutes, a.provider, a.reason, a.status, a.call_id, u.name AS booked_by, a.booked_at
 FROM appointments a
 JOIN contacts c ON c.id = a.contact_id
 LEFT JOIN users u ON u.id = a.booked_by";

/// Una clínica con la agenda encendida que esta persona puede ver, y su hora. Si no, como si no existiera.
async fn clinic(
    connection: &mut PgConnection,
    user: &CurrentUser,
    location_id: Uuid,
) -> Result<(Uuid, Tz), AppError> {
    let (organization_id, timezone): (Uuid, String) = sqlx::query_as(
        "SELECT l.organization_id, o.timezone FROM locations l
         JOIN organizations o ON o.id = l.organization_id
         WHERE l.id = $1 AND EXISTS (
             SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'appointments')",
    )
    .bind(location_id)
    .fetch_optional(connection)
    .await?
    .ok_or(AppError::NotFound)?;
    if user
        .roles_with(Permission::SeeContacts, organization_id, location_id)
        .is_empty()
    {
        return Err(AppError::NotFound);
    }
    let timezone = timezone
        .parse()
        .map_err(|_| anyhow::anyhow!("la empresa tiene una zona horaria que no existe"))?;
    Ok((organization_id, timezone))
}

async fn one(connection: &mut PgConnection, id: Uuid) -> sqlx::Result<Appointment> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE a.id = $1")))
        .bind(id)
        .fetch_one(connection)
        .await
}

/// Las citas pendientes del mismo médico que comparten algún minuto con esa.
async fn conflicts(
    connection: &mut PgConnection,
    appointment: &Appointment,
) -> sqlx::Result<Vec<Appointment>> {
    if appointment.provider.is_empty() || appointment.status != Status::Booked {
        return Ok(Vec::new());
    }
    // Ninguna dura más de ocho horas: basta mirar ese margen.
    let reach = TimeDelta::minutes(MAX_MINUTES.into());
    let near: Vec<Appointment> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE a.location_id = $1 AND a.id <> $2 AND a.status = 'booked'
           AND lower(a.provider) = lower($3) AND a.starts_at > $4 AND a.starts_at < $5
         ORDER BY a.starts_at, a.id"
    )))
    .bind(appointment.location_id)
    .bind(appointment.id)
    .bind(&appointment.provider)
    .bind(appointment.starts_at - reach)
    .bind(appointment.starts_at + reach)
    .fetch_all(connection)
    .await?;
    let own = (appointment.starts_at, appointment.minutes);
    Ok(near
        .into_iter()
        .filter(|other| overlaps(own, (other.starts_at, other.minutes)))
        .collect())
}

async fn record(
    tx: &mut PgConnection,
    id: Uuid,
    user_id: Uuid,
    at: DateTime<Utc>,
    detail: Log,
) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO appointment_events (appointment_id, at, user_id, detail) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(at)
        .bind(user_id)
        .bind(Jsonb(detail))
        .execute(tx)
        .await?;
    Ok(())
}

/// Una cita que esta persona puede tocar, bloqueada hasta que acabe el cambio.
async fn locked(
    tx: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<Appointment, AppError> {
    let location_id: Uuid =
        sqlx::query_scalar("SELECT location_id FROM appointments WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(AppError::NotFound)?;
    clinic(tx, user, location_id).await?;
    Ok(one(tx, id).await?)
}

/// De qué clínica y de quién es la cita.
struct Owner {
    organization_id: Uuid,
    location_id: Uuid,
    contact_id: Uuid,
}

async fn insert(
    tx: &mut PgConnection,
    owner: &Owner,
    draft: &Draft,
    call_id: Option<Uuid>,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> sqlx::Result<Uuid> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO appointments (id, organization_id, location_id, contact_id, call_id, starts_at, minutes,
                                   provider, reason, booked_by, booked_at)
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(owner.organization_id)
    .bind(owner.location_id)
    .bind(owner.contact_id)
    .bind(call_id)
    .bind(draft.starts_at)
    .bind(draft.minutes)
    .bind(&draft.provider)
    .bind(&draft.reason)
    .bind(user_id)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    let detail = Log::Booked {
        starts_at: draft.starts_at,
        minutes: draft.minutes,
        call_id,
    };
    record(tx, id, user_id, now, detail).await?;
    Ok(id)
}

/// La bandeja guardó una cita para una llamada: pasa a la agenda si la clínica la usa y se sabe
/// de qué paciente es. Si no, se queda solo en la tarea, como antes de que hubiera agenda.
pub async fn from_inbox(
    tx: &mut PgConnection,
    call_id: Uuid,
    starts_at: DateTime<Utc>,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> sqlx::Result<()> {
    let found: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT k.organization_id, k.location_id, k.contact_id FROM calls k
         WHERE k.id = $1 AND k.contact_id IS NOT NULL
           AND EXISTS (SELECT 1 FROM location_modules x
                       WHERE x.location_id = k.location_id AND x.module = 'appointments')
           AND NOT EXISTS (SELECT 1 FROM appointments a WHERE a.call_id = k.id AND a.status = 'booked')",
    )
    .bind(call_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((organization_id, location_id, contact_id)) = found else {
        return Ok(());
    };
    let owner = Owner {
        organization_id,
        location_id,
        contact_id,
    };
    let draft = Draft {
        starts_at,
        minutes: DEFAULT_MINUTES,
        provider: String::new(),
        reason: String::new(),
    };
    insert(tx, &owner, &draft, Some(call_id), user_id, now).await?;
    Ok(())
}

/// La llamada que suena o se está hablando, para agendar desde ella.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct LiveCall {
    call_id: Uuid,
    location_id: Uuid,
    /// Vacío: no se sabe quién llama.
    contact_id: Option<Uuid>,
    /// La clínica usa la agenda de citas.
    agenda: bool,
    /// Su próxima cita pendiente. Vacío: no tiene ninguna, o no se sabe quién llama.
    next_appointment_at: Option<DateTime<Utc>>,
}

/// La llamada con el identificador que le dio la centralita. Solo si es de una clínica de esta persona.
/// Vacío mientras la centralita no la ha anotado: el teléfono suena antes de que llegue aquí, y preguntar
/// pronto no es un error.
#[utoipa::path(get, path = "/api/voice-calls/{voice_id}", params(("voice_id" = String, Path)), responses(
    (status = OK, body = Option<LiveCall>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn live_call(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(voice_id): Path<String>,
) -> Result<Json<Option<LiveCall>>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let live = sqlx::query_as(
        "SELECT k.id AS call_id, k.location_id, k.contact_id,
                EXISTS (SELECT 1 FROM location_modules x
                        WHERE x.location_id = k.location_id AND x.module = 'appointments') AS agenda,
                (SELECT min(a.starts_at) FROM appointments a
                 WHERE a.contact_id = k.contact_id AND a.status = 'booked'
                   AND a.starts_at > COALESCE((SELECT now FROM demo_clock), now())) AS next_appointment_at
         FROM voice_calls v JOIN calls k ON k.id = v.call_id
         WHERE v.voice_id = $3 AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = k.organization_id
               AND (s.location_id IS NULL OR s.location_id = k.location_id))",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .bind(voice_id)
    .fetch_optional(&pool)
    .await?;
    Ok(Json(live))
}

#[utoipa::path(get, path = "/api/appointment-clinics", responses(
    (status = OK, body = Vec<AgendaClinic>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn agenda_clinics(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<AgendaClinic>>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let clinics = sqlx::query_as(
        "SELECT l.id, l.name FROM locations l
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
           AND EXISTS (SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'appointments')
         ORDER BY l.name",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(clinics))
}

#[utoipa::path(get, path = "/api/clinics/{id}/appointments", params(("id" = Uuid, Path), AgendaQuery), responses(
    (status = OK, body = Agenda),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn agenda(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(location_id): Path<Uuid>,
    Query(query): Query<AgendaQuery>,
) -> Result<Json<Agenda>, AppError> {
    let mut connection = pool.acquire().await?;
    let (organization_id, timezone) = clinic(&mut connection, &user, location_id).await?;
    let (from, to) = window(query.view, query.day, timezone);
    // También las que empezaron antes y siguen: una de las once y media a la una cuenta en la tarde.
    let appointments = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE a.location_id = $1 AND a.starts_at < $3
           AND a.starts_at + a.minutes * interval '1 minute' > $2
         ORDER BY a.starts_at, a.id"
    )))
    .bind(location_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *connection)
    .await?;
    let now = clock::now(&mut connection).await?;
    let providers = sqlx::query_scalar(
        "SELECT min(provider) FROM appointments
         WHERE location_id = $1 AND provider <> '' AND booked_at > $2
         GROUP BY lower(provider) ORDER BY min(provider) LIMIT 50",
    )
    .bind(location_id)
    .bind(now - TimeDelta::days(180))
    .fetch_all(&mut *connection)
    .await?;
    audit::listed(
        &mut connection,
        user.id,
        &[organization_id],
        audit::List::Appointments,
    )
    .await?;
    let suggested_start = hours::load(&mut connection, location_id)
        .await?
        .next_slot(now.max(from));
    Ok(Json(Agenda {
        now,
        suggested_start,
        from,
        to,
        timezone: timezone.name().to_owned(),
        appointments,
        providers,
    }))
}

/// Cuántos días atrás se buscan los pacientes que no vinieron.
pub const MISSED_DAYS: i64 = 14;

/// Los pacientes que no vinieron estos días y no tienen otra cita después: para volver a llamarlos.
#[utoipa::path(get, path = "/api/clinics/{id}/appointments/missed", params(("id" = Uuid, Path)), responses(
    (status = OK, body = Vec<Appointment>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn missed(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(location_id): Path<Uuid>,
) -> Result<Json<Vec<Appointment>>, AppError> {
    let mut connection = pool.acquire().await?;
    let (organization_id, _) = clinic(&mut connection, &user, location_id).await?;
    let now = clock::now(&mut connection).await?;
    // Una fila por paciente, con la última vez que faltó.
    let latest = SELECT.replacen("SELECT", "SELECT DISTINCT ON (a.contact_id)", 1);
    let missed = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM ({latest} WHERE a.location_id = $1 AND a.status = 'missed' AND a.starts_at >= $2
           AND NOT EXISTS (SELECT 1 FROM appointments later
                           WHERE later.contact_id = a.contact_id AND later.starts_at > a.starts_at
                             AND later.status IN ('booked', 'attended'))
         ORDER BY a.contact_id, a.starts_at DESC) m
         ORDER BY m.starts_at DESC, m.id"
    )))
    .bind(location_id)
    .bind(now - TimeDelta::days(MISSED_DAYS))
    .fetch_all(&mut *connection)
    .await?;
    audit::listed(
        &mut connection,
        user.id,
        &[organization_id],
        audit::List::Appointments,
    )
    .await?;
    Ok(Json(missed))
}

#[utoipa::path(post, path = "/api/clinics/{id}/appointments", params(("id" = Uuid, Path)), request_body = NewAppointment, responses(
    (status = CREATED, body = Saved),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = CONFLICT, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn book(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(location_id): Path<Uuid>,
    Json(new): Json<NewAppointment>,
) -> Result<(StatusCode, Json<Saved>), AppError> {
    let mut tx = pool.begin().await?;
    let (organization_id, _) = clinic(&mut tx, &user, location_id).await?;
    // El paciente tiene que ser de esta clínica.
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM contacts WHERE id = $1 AND location_id = $2)",
    )
    .bind(new.contact_id)
    .bind(location_id)
    .fetch_one(&mut *tx)
    .await?;
    if !found {
        return Err(AppError::NotFound);
    }
    let now = clock::now(&mut tx).await?;
    let draft = Draft::check(new.starts_at, new.minutes, &new.provider, &new.reason, now)
        .map_err(AppError::Invalid)?;
    if !new.duplicate_ok {
        // La misma cita dos veces casi siempre es un descuido: se pregunta antes de guardarla.
        let twice: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM appointments
             WHERE contact_id = $1 AND location_id = $2 AND status = 'booked' AND starts_at = $3)",
        )
        .bind(new.contact_id)
        .bind(location_id)
        .bind(draft.starts_at)
        .fetch_one(&mut *tx)
        .await?;
        if twice {
            return Err(AppError::Duplicate);
        }
    }
    if let Some(call_id) = new.call_id {
        // Solo una llamada de esta misma clínica.
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM calls WHERE id = $1 AND location_id = $2)",
        )
        .bind(call_id)
        .bind(location_id)
        .fetch_one(&mut *tx)
        .await?;
        if !found {
            return Err(AppError::NotFound);
        }
    }
    let owner = Owner {
        organization_id,
        location_id,
        contact_id: new.contact_id,
    };
    let id = insert(&mut tx, &owner, &draft, new.call_id, user.id, now).await?;
    if let Some(call_id) = new.call_id {
        // La llamada acabó en cita: cuenta en el informe, y su tarea de la bandeja ya no hace falta.
        reports::add_tag(&mut tx, call_id, Tag::AppointmentBooked, Some(user.id), now).await?;
        inbox::booked_elsewhere(&mut tx, call_id, user.id, draft.starts_at, now).await?;
    }
    let appointment = one(&mut tx, id).await?;
    let conflicts = conflicts(&mut tx, &appointment).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(Saved {
            appointment,
            conflicts,
        }),
    ))
}

#[utoipa::path(put, path = "/api/appointments/{id}", params(("id" = Uuid, Path)), request_body = AppointmentChange, responses(
    (status = OK, body = Saved),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn reschedule(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(change): Json<AppointmentChange>,
) -> Result<Json<Saved>, AppError> {
    let mut tx = pool.begin().await?;
    let before = locked(&mut tx, &user, id).await?;
    if !can_move(before.status) {
        return Err(AppError::Invalid("solo se cambia una cita pendiente"));
    }
    let now = clock::now(&mut tx).await?;
    let draft = Draft::check(
        change.starts_at,
        change.minutes,
        &change.provider,
        &change.reason,
        now,
    )
    .map_err(AppError::Invalid)?;
    sqlx::query("UPDATE appointments SET starts_at = $2, minutes = $3, provider = $4, reason = $5 WHERE id = $1")
        .bind(id)
        .bind(draft.starts_at)
        .bind(draft.minutes)
        .bind(&draft.provider)
        .bind(&draft.reason)
        .execute(&mut *tx)
        .await?;
    let detail = Log::Changed {
        from: before.starts_at,
        to: draft.starts_at,
        minutes: draft.minutes,
        provider: before.provider != draft.provider,
        reason: before.reason != draft.reason,
    };
    record(&mut tx, id, user.id, now, detail).await?;
    let appointment = one(&mut tx, id).await?;
    let conflicts = conflicts(&mut tx, &appointment).await?;
    tx.commit().await?;
    Ok(Json(Saved {
        appointment,
        conflicts,
    }))
}

#[utoipa::path(put, path = "/api/appointments/{id}/status", params(("id" = Uuid, Path)), request_body = StatusChange, responses(
    (status = OK, body = Appointment),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_status(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(change): Json<StatusChange>,
) -> Result<Json<Appointment>, AppError> {
    let mut tx = pool.begin().await?;
    let before = locked(&mut tx, &user, id).await?;
    let now = clock::now(&mut tx).await?;
    self::change(before.status, change.status, before.starts_at, now).map_err(AppError::Invalid)?;
    sqlx::query("UPDATE appointments SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(change.status)
        .execute(&mut *tx)
        .await?;
    record(
        &mut tx,
        id,
        user.id,
        now,
        Log::Status {
            from: before.status,
            to: change.status,
        },
    )
    .await?;
    let appointment = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(appointment))
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone};
    use chrono_tz::America::Chicago;

    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    const NOW: &str = "2026-12-16T15:00:00Z";

    #[test]
    fn una_cita_nueva_se_limpia_y_se_comprueba() {
        let draft = Draft::check(
            at("2026-12-17T15:00:00Z"),
            30,
            "  Dra. Ruiz ",
            " Limpieza ",
            at(NOW),
        )
        .unwrap();
        assert_eq!(
            (
                draft.minutes,
                draft.provider.as_str(),
                draft.reason.as_str()
            ),
            (30, "Dra. Ruiz", "Limpieza")
        );
        // Se puede apuntar una de esta mañana que se dio por teléfono y no se anotó.
        assert!(Draft::check(at("2026-12-16T09:00:00Z"), 30, "", "", at(NOW)).is_ok());
        for minutes in [0, 3, 7, 485, -5] {
            assert!(
                Draft::check(at("2026-12-17T15:00:00Z"), minutes, "", "", at(NOW)).is_err(),
                "{minutes}"
            );
        }
        for starts in ["2026-12-15T14:59:00Z", "2027-12-17T15:00:01Z"] {
            assert!(
                Draft::check(at(starts), 30, "", "", at(NOW)).is_err(),
                "{starts}"
            );
        }
        assert!(
            Draft::check(at("2026-12-17T15:00:00Z"), 30, &"x".repeat(81), "", at(NOW)).is_err()
        );
        assert!(
            Draft::check(
                at("2026-12-17T15:00:00Z"),
                30,
                "",
                &"x".repeat(201),
                at(NOW)
            )
            .is_err()
        );
        // Cuenta letras, no bytes: «ñ» y las tildes no restan espacio.
        assert!(
            Draft::check(
                at("2026-12-17T15:00:00Z"),
                30,
                &"ñ".repeat(80),
                &"é".repeat(200),
                at(NOW)
            )
            .is_ok()
        );
    }

    #[test]
    fn vino_o_no_vino_solo_cuando_ya_ha_llegado_la_hora() {
        let past = at("2026-12-16T14:00:00Z");
        let future = at("2026-12-16T16:00:00Z");
        for to in [Status::Attended, Status::Missed] {
            assert!(change(Status::Booked, to, past, at(NOW)).is_ok());
            assert!(change(Status::Booked, to, future, at(NOW)).is_err());
        }
    }

    #[test]
    fn se_puede_corregir_un_estado_pero_no_cancelar_una_cita_a_la_que_ya_vino() {
        let past = at("2026-12-16T14:00:00Z");
        assert!(change(Status::Booked, Status::Cancelled, past, at(NOW)).is_ok());
        assert!(change(Status::Cancelled, Status::Booked, past, at(NOW)).is_ok());
        assert!(change(Status::Missed, Status::Attended, past, at(NOW)).is_ok());
        assert!(change(Status::Attended, Status::Booked, past, at(NOW)).is_ok());
        assert!(change(Status::Attended, Status::Cancelled, past, at(NOW)).is_err());
        // Dejarla como estaba no es un cambio.
        assert!(change(Status::Booked, Status::Booked, past, at(NOW)).is_err());
    }

    #[test]
    fn solo_se_cambia_de_dia_una_cita_pendiente() {
        assert!(can_move(Status::Booked));
        for status in [Status::Attended, Status::Missed, Status::Cancelled] {
            assert!(!can_move(status), "{status:?}");
        }
    }

    #[test]
    fn dos_citas_se_pisan_si_comparten_algun_minuto() {
        let nine = at("2026-12-17T15:00:00Z");
        assert!(overlaps((nine, 30), (at("2026-12-17T15:15:00Z"), 30)));
        assert!(overlaps((nine, 60), (at("2026-12-17T15:15:00Z"), 15)));
        // Una empieza justo cuando acaba la otra.
        assert!(!overlaps((nine, 30), (at("2026-12-17T15:30:00Z"), 30)));
        assert!(!overlaps((at("2026-12-17T15:30:00Z"), 30), (nine, 30)));
    }

    #[test]
    fn el_dia_y_la_semana_van_en_la_hora_de_la_clinica() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        assert_eq!(
            window(View::Day, day, Chicago),
            (at("2026-12-16T06:00:00Z"), at("2026-12-17T06:00:00Z"))
        );
        // Un miércoles: la semana va de lunes a lunes.
        assert_eq!(
            window(View::Week, day, Chicago),
            (at("2026-12-14T06:00:00Z"), at("2026-12-21T06:00:00Z"))
        );
        // El día en que se atrasa el reloj dura 25 horas.
        let longer = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let (from, to) = window(View::Day, longer, Chicago);
        assert_eq!((to - from).num_hours(), 25);
        assert_eq!(
            from,
            Chicago
                .with_ymd_and_hms(2026, 11, 1, 0, 0, 0)
                .unwrap()
                .to_utc()
        );
    }
}
