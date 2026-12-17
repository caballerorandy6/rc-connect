//! Teléfono del navegador y lectura de lo que anota la centralita.
//!
//! La centralita no consulta a la aplicación: escribe cada paso en un archivo y aquí se lee.
//! Si la aplicación se para, las llamadas siguen y se pone al día al volver.

use std::{
    io::{ErrorKind, SeekFrom},
    path::{Path as FilePath, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use axum::{
    Json,
    extract::{Path, State},
    http::header,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, PgPool};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::Permission,
    audio::{self, Store},
    auth::CurrentUser,
    call_log::{CallRef, record},
    calls::{Event, EventKind, Target, Topic, Unreached},
    clock,
    error::{AppError, ErrorBody},
    hours, monitoring,
    routes::AppState,
};

const POLL: Duration = Duration::from_millis(400);
const SHARE: Duration = Duration::from_secs(1);
const TIDY: Duration = Duration::from_secs(5);
/// Sin llamadas durante este rato, lo ya leído se borra: lleva teléfonos.
const QUIET: Duration = Duration::from_secs(60);
const MAX_READ: u64 = 1 << 20;
/// Lo que anota la centralita al arrancar.
const RESTARTED: &str = "restarted";

/// Dónde está la centralita y cómo entra el navegador.
#[derive(Clone, Debug)]
pub struct Voice {
    /// Su carpeta tiene `eventos/eventos.csv`, `mensajes/`, `grabaciones/` y `horarios/`.
    pub store: Store,
    pub ws_url: String,
    pub turn_url: String,
    /// Clave común de la demo. La versión real necesita una temporal por persona.
    pub password: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    at: DateTime<Utc>,
    kind: EventKind,
    leg: u8,
    /// Identificador de la llamada en la centralita; también es el nombre del mensaje de voz.
    call: String,
    dialed: String,
    /// El teléfono de quien llama; en «ANSWER», la extensión que contesta.
    caller: String,
}

#[derive(Deserialize)]
struct Detail {
    extra: String,
}

/// Separa la hora y el texto de una línea.
fn split(line: &str) -> Option<(DateTime<Utc>, String)> {
    let (time, detail) = line.split_once('|')?;
    let (seconds, micros) = time.split_once('.')?;
    let micros: u32 = format!("{micros:0<6}").get(..6)?.parse().ok()?;
    let at = DateTime::from_timestamp(seconds.parse().ok()?, micros * 1_000)?;
    let detail: Detail = serde_json::from_str(detail).ok()?;
    Some((at, detail.extra))
}

fn parse(at: DateTime<Utc>, extra: &str) -> Option<Step> {
    let [step, leg, call, dialed, caller] = extra.split('|').collect::<Vec<_>>().try_into().ok()?;
    let leg: u8 = leg.parse().ok()?;
    if call.is_empty()
        || !call
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    let not_reached = |reason| EventKind::NotReached { leg, reason };
    let kind = match step {
        "started" => EventKind::Started,
        "closed" => EventKind::Closed,
        "menu-1" => EventKind::MenuChosen {
            topic: Topic::Appointments,
        },
        "menu-2" => EventKind::MenuChosen {
            topic: Topic::Billing,
        },
        // Se ofrece a personas que contestan con un botón; no hay máquinas que descuelguen.
        "ringing" => EventKind::Ringing {
            leg,
            target: Target::Agent,
        },
        "ANSWER" => EventKind::Answered { leg },
        "BUSY" => not_reached(Unreached::Busy),
        "NOANSWER" => not_reached(Unreached::NoAnswer),
        "CHANUNAVAIL" | "CONGESTION" => not_reached(Unreached::Failed),
        "voicemail" => EventKind::VoicemailLeft,
        "recorded" => EventKind::Recorded,
        "ended" => EventKind::Ended,
        _ => return None,
    };
    Some(Step {
        at,
        kind,
        leg,
        call: call.into(),
        dialed: dialed.into(),
        caller: caller.into(),
    })
}

impl Step {
    /// El mismo paso da siempre la misma clave, así que leerlo dos veces no cambia nada.
    fn event(&self, at: DateTime<Utc>) -> Event {
        let (name, order) = match self.kind {
            EventKind::Started => ("started", 0),
            EventKind::Closed => ("closed", 1),
            EventKind::MenuChosen { .. } => ("menu", 1),
            EventKind::Ringing { .. } => ("ringing", 1),
            EventKind::Answered { .. } => ("answered", 2),
            EventKind::NotReached { .. } => ("not-reached", 3),
            EventKind::VoicemailLeft => ("voicemail", 4),
            EventKind::Recorded => ("recorded", 4),
            _ => ("ended", 5),
        };
        Event {
            key: format!("voice-{name}-{}", self.leg),
            sequence: i32::from(self.leg) * 10 + order,
            at,
            kind: self.kind.clone(),
        }
    }

    fn call_id(&self) -> Uuid {
        let digest = Sha256::digest(format!("voice:{}", self.call));
        let mut id = [0; 16];
        id.copy_from_slice(&digest[..16]);
        Uuid::from_bytes(id)
    }
}

/// Mantiene al día el horario que lee la centralita. Si la aplicación se para, sigue valiendo.
pub async fn share_hours(pool: PgPool, dir: PathBuf) {
    let dir = dir.join("horarios");
    loop {
        if let Err(error) = write_hours(&pool, &dir).await {
            tracing::warn!(?error, "no se pudo dejar el horario a la centralita");
            monitoring::report("horarios", &monitoring::name_of(&error));
        }
        tokio::time::sleep(SHARE).await;
    }
}

/// Un archivo por número: si hay menú, si se graba y los ratos en que está abierta, en segundos desde 1970.
pub async fn write_hours(pool: &PgPool, dir: &FilePath) -> Result<()> {
    let mut connection = pool.acquire().await?;
    let is_demo: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM demo_clock)")
        .fetch_one(&mut *connection)
        .await?;
    let now = clock::now(&mut connection).await?;
    let lines: Vec<(String, Uuid, bool, bool)> = sqlx::query_as(
        "SELECT p.number, l.id, l.phone_menu, l.record_calls FROM phone_lines p JOIN locations l ON l.id = p.location_id",
    )
    .fetch_all(&mut *connection)
    .await?;
    for (number, location_id, menu, record) in lines {
        let week = hours::load(&mut connection, location_id).await?;
        let mut text = format!("menu {}\ngrabar {}\n", u8::from(menu), u8::from(record));
        // El reloj de la demo no avanza solo: está abierta o cerrada hasta que alguien lo mueva.
        if week.always_open() || is_demo && week.is_open(now) {
            text += "0 99999999999\n";
        } else if !is_demo {
            for (opens, closes) in week.spans(now) {
                text += &format!("{} {}\n", opens.timestamp(), closes.timestamp());
            }
        }
        let path = dir.join(&number);
        if tokio::fs::read_to_string(&path).await.ok().as_ref() == Some(&text) {
            continue;
        }
        // Se cambia de una vez, para que la centralita nunca lo lea a medias.
        let draft = dir.join(format!("{number}.nuevo"));
        tokio::fs::write(&draft, text).await?;
        tokio::fs::rename(&draft, &path).await?;
    }
    Ok(())
}

/// Lee sin parar lo que anota la centralita y cuida de los audios.
pub async fn follow(pool: PgPool, store: Store) {
    let path = store.dir.join("eventos/eventos.csv");
    let mut tidied = Instant::now();
    loop {
        match catch_up(&pool, &path).await {
            Ok(true) if tidied.elapsed() >= TIDY => {
                if let Err(error) = store.tidy(&pool).await {
                    tracing::warn!(?error, "no se pudo cuidar de los audios");
                    monitoring::report("audios", &monitoring::name_of(&error));
                }
                tidied = Instant::now();
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(?error, "no se pudieron leer los eventos de la centralita");
            }
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Guarda los pasos nuevos y, en la misma transacción, hasta dónde se ha leído.
/// Dice si ya no queda nada por leer.
///
/// Lo leído se borra en dos pasos: se aparta el archivo, y la vez siguiente se lee lo que pudiera
/// haber entrado en ese instante y se elimina. La centralita empieza otro por su cuenta.
pub async fn catch_up(pool: &PgPool, path: &FilePath) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let position: i64 = sqlx::query_scalar("SELECT position FROM voice_log FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    let aside = path.with_extension("leido");
    let is_aside = tokio::fs::try_exists(&aside).await?;
    let mut file = match tokio::fs::File::open(if is_aside { &aside } else { path }).await {
        Ok(file) => file,
        // Todavía no ha habido llamadas.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata().await?;
    let length = metadata.len();
    // Si el archivo es más corto que lo leído, es uno nuevo.
    let start = u64::try_from(position)?;
    let start = if start > length { 0 } else { start };
    if start == length {
        if is_aside {
            // Si se cortara aquí, se volvería a leer entero, y los pasos repetidos no cambian nada.
            sqlx::query("UPDATE voice_log SET position = 0")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            tokio::fs::remove_file(&aside).await?;
            return Ok(false);
        }
        if length > 0 && metadata.modified()?.elapsed().unwrap_or_default() >= QUIET {
            tokio::fs::rename(path, &aside).await?;
        }
        return Ok(true);
    }
    file.seek(SeekFrom::Start(start)).await?;
    let mut bytes = Vec::new();
    file.take(MAX_READ).read_to_end(&mut bytes).await?;
    // La última línea puede estar a medio escribir.
    let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        return Ok(false);
    };
    // El mismo turno que usan las simulaciones y el reinicio de la demo.
    sqlx::query("SELECT now FROM demo_clock FOR UPDATE")
        .execute(&mut *tx)
        .await?;
    for line in String::from_utf8_lossy(&bytes[..end]).lines() {
        if line.is_empty() {
            continue;
        }
        let mut point = tx.begin().await?;
        let saved = match split(line) {
            Some((at, extra)) if extra == RESTARTED => close_interrupted(&mut point, at).await,
            Some((at, extra)) => match parse(at, &extra) {
                Some(step) => save(&mut point, &step).await,
                None => Err(anyhow!("no se entiende")),
            },
            None => Err(anyhow!("no se entiende")),
        };
        match saved {
            Ok(()) => point.commit().await?,
            Err(error) if is_temporary(&error) => return Err(error),
            // Sin el texto de la línea: lleva el teléfono de quien llama.
            Err(error) => {
                point.rollback().await?;
                tracing::error!(?error, "se descarta una línea de la centralita");
                monitoring::report("centralita", &monitoring::name_of(&error));
            }
        }
    }
    sqlx::query("UPDATE voice_log SET position = $1")
        .bind(i64::try_from(start + end as u64 + 1)?)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(false)
}

/// Un fallo de los datos se repetiría siempre; uno de la base de datos se puede reintentar.
fn is_temporary(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<sqlx::Error>() {
        Some(sqlx::Error::Database(error)) => !error
            .code()
            .is_some_and(|code| code.starts_with("22") || code.starts_with("23")),
        other => other.is_some(),
    }
}

#[derive(sqlx::FromRow)]
struct Interrupted {
    #[sqlx(flatten)]
    call: CallRef,
    at: DateTime<Utc>,
}

/// La centralita acaba de arrancar: las llamadas que tenía se cortaron sin anotar el final.
async fn close_interrupted(tx: &mut PgConnection, at: DateTime<Utc>) -> Result<()> {
    let calls: Vec<Interrupted> = sqlx::query_as(
        "SELECT k.id, k.organization_id, k.location_id, k.contact_id, $1 + v.shift AS at
         FROM voice_calls v JOIN calls k ON k.id = v.call_id
         WHERE k.ended_at IS NULL ORDER BY k.id",
    )
    .bind(at)
    .fetch_all(&mut *tx)
    .await?;
    for Interrupted { call, at } in calls {
        let event = Event {
            key: "voice-restarted".into(),
            sequence: i32::from(u8::MAX) * 10 + 9,
            at,
            kind: EventKind::Ended,
        };
        record(tx, &call, &event).await?;
        move_clock(tx, at).await?;
    }
    Ok(())
}

async fn move_clock(tx: &mut PgConnection, at: DateTime<Utc>) -> sqlx::Result<()> {
    sqlx::query("UPDATE demo_clock SET now = GREATEST(now, $1)")
        .bind(at)
        .execute(tx)
        .await?;
    Ok(())
}

async fn save(tx: &mut PgConnection, step: &Step) -> Result<()> {
    let id = step.call_id();
    // Una llamada empezada no cambia de sede aunque cambie su número.
    let line: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT organization_id, location_id FROM calls WHERE id = $1
         UNION ALL
         SELECT organization_id, location_id FROM phone_lines
         WHERE number = $2 AND NOT EXISTS (SELECT 1 FROM calls WHERE id = $1)",
    )
    .bind(id)
    .bind(&step.dialed)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((organization_id, location_id)) = line else {
        tracing::warn!("llamada a un número que no es de ninguna sede");
        return Ok(());
    };
    // En la demo, la llamada empieza a la hora del reloj de la demo y dura lo que dura de verdad.
    let at: Option<DateTime<Utc>> = if step.kind == EventKind::Started {
        sqlx::query_scalar(
            "SELECT COALESCE((SELECT $2 + shift FROM voice_calls WHERE call_id = $1),
                             (SELECT now FROM demo_clock), $2)",
        )
        .bind(id)
        .bind(step.at)
        .fetch_one(&mut *tx)
        .await?
    } else {
        sqlx::query_scalar("SELECT $2 + shift FROM voice_calls WHERE call_id = $1")
            .bind(id)
            .bind(step.at)
            .fetch_optional(&mut *tx)
            .await?
    };
    // Sin principio: la demo se reinició a mitad de la llamada.
    let Some(at) = at else {
        return Ok(());
    };
    // Con dos contactos para un mismo teléfono no se supone cuál llamó.
    let people: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM contacts WHERE location_id = $1 AND phone = $2")
            .bind(location_id)
            .bind(&step.caller)
            .fetch_all(&mut *tx)
            .await?;
    let call = CallRef {
        id,
        organization_id,
        location_id,
        contact_id: match people[..] {
            [person] => Some(person),
            _ => None,
        },
    };
    record(tx, &call, &step.event(at)).await?;
    sqlx::query(
        "INSERT INTO voice_calls (call_id, voice_id, dialed, shift, caller)
         VALUES ($1, $2, $3, $4 - $5, $6)
         ON CONFLICT (call_id) DO NOTHING",
    )
    .bind(id)
    .bind(&step.call)
    .bind(&step.dialed)
    .bind(at)
    .bind(step.at)
    .bind(phone_number(&step.caller))
    .execute(&mut *tx)
    .await?;
    if let EventKind::Answered { leg } = step.kind {
        // Si la extensión cambia después de manos, aquí sigue quien contestó.
        sqlx::query(
            "INSERT INTO call_answers (call_id, leg, user_id)
             SELECT $1, $2, u.id FROM users u
             WHERE u.extension = $3 AND EXISTS (
                 SELECT 1 FROM memberships WHERE user_id = u.id AND organization_id = $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(i16::from(leg))
        .bind(&step.caller)
        .bind(organization_id)
        .execute(&mut *tx)
        .await?;
    }
    if step.kind == EventKind::Recorded {
        // Si nadie llegó a contestar, el archivo está vacío.
        sqlx::query(
            "UPDATE voice_calls SET has_recording = EXISTS (
                 SELECT 1 FROM call_events WHERE call_id = $1 AND key LIKE 'voice-answered-%')
             WHERE call_id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    if step.kind == EventKind::VoicemailLeft {
        sqlx::query("UPDATE voice_calls SET has_voicemail = true WHERE call_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    move_clock(tx, at).await?;
    Ok(())
}

/// Quien oculta su número llega como texto: no es un teléfono al que llamar.
fn phone_number(caller: &str) -> Option<&str> {
    let digits = caller.strip_prefix('+').unwrap_or(caller);
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())).then_some(caller)
}

/// Lo que necesita el navegador para conectarse a la centralita.
#[derive(Serialize, ToSchema)]
pub struct PhoneAccount {
    extension: String,
    password: String,
    ws_url: String,
    turn_url: String,
}

impl PhoneAccount {
    fn new(voice: &Voice, extension: String) -> Self {
        Self {
            extension,
            password: voice.password.clone(),
            ws_url: voice.ws_url.clone(),
            turn_url: voice.turn_url.clone(),
        }
    }
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Colleague {
    name: String,
    extension: String,
    /// Comparte alguna clínica con quien pregunta.
    near: bool,
    /// Sus clínicas. Vacío si trabaja para toda la empresa.
    locations: Vec<String>,
}

/// A qué clínica pertenece cada número.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Line {
    number: String,
    location: String,
}

#[derive(Serialize, ToSchema)]
pub struct Phone {
    account: PhoneAccount,
    /// Los números de la empresa, para saber a qué clínica llaman.
    lines: Vec<Line>,
    /// A quién se le puede pasar una llamada.
    colleagues: Vec<Colleague>,
}

#[derive(Serialize, ToSchema)]
pub struct MyPhone {
    /// Vacío: esta persona no tiene teléfono o no hay centralita.
    phone: Option<Phone>,
}

#[utoipa::path(get, path = "/api/phone", responses(
    (status = OK, body = MyPhone),
    (status = UNAUTHORIZED, body = ErrorBody),
))]
pub async fn phone(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<MyPhone>, AppError> {
    let extension: Option<String> = sqlx::query_scalar("SELECT extension FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
    let (Some(voice), Some(extension)) = (&state.voice, extension) else {
        return Ok(Json(MyPhone { phone: None }));
    };
    let colleagues = sqlx::query_as(
        "SELECT u.name, u.extension,
                COALESCE(bool_or(m.location_id IN (
                    SELECT location_id FROM memberships WHERE user_id = $1 AND location_id IS NOT NULL
                )), false) AS near,
                COALESCE(array_agg(DISTINCT l.name) FILTER (WHERE l.id IS NOT NULL), '{}') AS locations
         FROM users u
         JOIN memberships m ON m.user_id = u.id
         LEFT JOIN locations l ON l.id = m.location_id
         WHERE u.extension IS NOT NULL AND u.id <> $1
           AND m.organization_id IN (SELECT organization_id FROM memberships WHERE user_id = $1)
         GROUP BY u.id
         ORDER BY u.name",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    let lines = sqlx::query_as(
        "SELECT p.number, l.name AS location FROM phone_lines p JOIN locations l ON l.id = p.location_id
         WHERE p.organization_id IN (SELECT organization_id FROM memberships WHERE user_id = $1)
         ORDER BY p.number",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(MyPhone {
        phone: Some(Phone {
            account: PhoneAccount::new(voice, extension),
            lines,
            colleagues,
        }),
    }))
}

/// El teléfono inventado desde el que llama el paciente de la demo.
#[derive(Serialize, ToSchema)]
pub struct DemoCaller {
    account: PhoneAccount,
    lines: Vec<Line>,
}

#[utoipa::path(get, path = "/api/demo/caller", responses(
    (status = OK, body = DemoCaller),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn demo_caller(State(state): State<AppState>) -> Result<Json<DemoCaller>, AppError> {
    let voice = state.voice.as_ref().ok_or(AppError::NotFound)?;
    let lines: Vec<Line> = sqlx::query_as(
        "SELECT p.number, l.name AS location FROM phone_lines p
         JOIN locations l ON l.id = p.location_id
         JOIN organizations o ON o.id = l.organization_id WHERE o.is_demo ORDER BY p.number",
    )
    .fetch_all(&state.pool)
    .await?;
    if lines.is_empty() {
        return Err(AppError::NotFound);
    }
    Ok(Json(DemoCaller {
        account: PhoneAccount::new(voice, "paciente".into()),
        lines,
    }))
}

/// El mensaje de voz lo oye quien puede devolver la llamada.
#[utoipa::path(get, path = "/api/calls/{id}/voicemail", params(("id" = Uuid, Path)), responses(
    (status = OK, content_type = "audio/wav", body = Vec<u8>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn voicemail(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    audio(&state, &user, id, true).await
}

/// La conversación solo la oye quien tiene ese permiso, y cada intento queda anotado.
#[utoipa::path(get, path = "/api/calls/{id}/recording", params(("id" = Uuid, Path)), responses(
    (status = OK, content_type = "audio/wav", body = Vec<u8>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn recording(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    audio(&state, &user, id, false).await
}

async fn audio(
    state: &AppState,
    user: &CurrentUser,
    id: Uuid,
    voicemail: bool,
) -> Result<impl IntoResponse + use<>, AppError> {
    let found: Option<(Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT k.organization_id, k.location_id, k.contact_id, v.voice_id
         FROM voice_calls v JOIN calls k ON k.id = v.call_id
         WHERE k.id = $1 AND CASE WHEN $2 THEN v.has_voicemail ELSE v.has_recording END",
    )
    .bind(id)
    .bind(voicemail)
    .fetch_optional(&state.pool)
    .await?;
    let (Some(voice), Some((organization_id, location_id, contact_id, name))) =
        (&state.voice, found)
    else {
        return Err(AppError::NotFound);
    };
    let can = |permission| {
        !user
            .roles_with(permission, organization_id, location_id)
            .is_empty()
    };
    if !can(Permission::SeeContacts) {
        return Err(AppError::NotFound);
    }
    let allowed = voicemail || can(Permission::HearRecordings);
    // Primero se anota: si no se puede registrar, no se entrega el audio.
    sqlx::query(
        "INSERT INTO recording_access
             (call_id, organization_id, location_id, contact_id, user_id, allowed, voicemail, at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE((SELECT now FROM demo_clock), now()))",
    )
    .bind(id)
    .bind(organization_id)
    .bind(location_id)
    .bind(contact_id)
    .bind(user.id)
    .bind(allowed)
    .bind(voicemail)
    .execute(&state.pool)
    .await?;
    if !allowed {
        return Err(AppError::Forbidden);
    }
    let folder = if voicemail {
        audio::VOICEMAILS
    } else {
        audio::RECORDINGS
    };
    let audio = voice.store.load(folder, &name).await?;
    Ok(([(header::CONTENT_TYPE, "audio/wav")], audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Option<Step> {
        let (at, extra) = split(line)?;
        parse(at, &extra)
    }

    fn line(detail: &str) -> String {
        format!("1797440513.364097|{{\"extra\":\"{detail}\"}}")
    }

    #[test]
    fn lee_cada_paso_de_la_centralita() {
        let ringing = EventKind::Ringing {
            leg: 1,
            target: Target::Agent,
        };
        let unreached = |reason| EventKind::NotReached { leg: 2, reason };
        for (step, kind) in [
            ("started|0", EventKind::Started),
            ("ringing|1", ringing),
            ("ANSWER|1", EventKind::Answered { leg: 1 }),
            ("BUSY|2", unreached(Unreached::Busy)),
            ("NOANSWER|2", unreached(Unreached::NoAnswer)),
            ("CHANUNAVAIL|2", unreached(Unreached::Failed)),
            ("CONGESTION|2", unreached(Unreached::Failed)),
            ("voicemail|1", EventKind::VoicemailLeft),
            ("ended|1", EventKind::Ended),
        ] {
            let parsed = read(&line(&format!("{step}|1797440513.1|8001|+17135550100"))).unwrap();
            assert_eq!(parsed.kind, kind, "{step}");
            assert_eq!(parsed.at.timestamp_micros(), 1_797_440_513_364_097);
            assert_eq!(parsed.call, "1797440513.1");
            assert_eq!(parsed.dialed, "8001");
            assert_eq!(parsed.caller, "+17135550100");
        }
    }

    #[test]
    fn descarta_lo_que_no_entiende_y_nombres_de_archivo_peligrosos() {
        for text in [
            "",
            "hola",
            "x|{\"extra\":\"started|0|1.1|8001|\"}",
            "1.5|{\"extra\":\"started|0\"}",
            "1.5|{\"extra\":\"otro|0|1.1|8001|\"}",
            "1.5|{\"extra\":\"ringing|x|1.1|8001|\"}",
            "1.5|{\"extra\":\"started|0||8001|\"}",
            "1.5|{\"extra\":\"started|0|../1|8001|\"}",
        ] {
            assert!(read(text).is_none(), "{text}");
        }
    }

    #[test]
    fn los_pasos_repetidos_son_el_mismo_evento() {
        let one = read(&line("ringing|1|1.1|8001|"))
            .unwrap()
            .event(DateTime::UNIX_EPOCH);
        let again = read(&line("ringing|1|1.1|8001|"))
            .unwrap()
            .event(DateTime::UNIX_EPOCH);
        let other = read(&line("ringing|2|1.1|8001|"))
            .unwrap()
            .event(DateTime::UNIX_EPOCH);
        assert_eq!(one, again);
        assert_ne!(one.key, other.key);
        assert!(one.sequence < other.sequence);
    }
}
