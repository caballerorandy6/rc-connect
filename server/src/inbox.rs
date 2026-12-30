//! Bandeja para recuperar llamadas: guarda las tareas y aplica las reglas de `tasks`.

use std::cmp::Reverse;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, types::Json as Jsonb};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Permission, manages},
    appointments, audit,
    auth::CurrentUser,
    call_log::CallRef,
    calls::{Outcome, Summary, Topic},
    clock,
    error::{AppError, ErrorBody},
    fax, hours,
    reports::{self, Tag},
    tasks::{Action, Actor, AttemptResult, Reason, TaskKind, check, reasons},
    texting,
};

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum TaskChange {
    Person(Action),
    System(SystemChange),
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SystemChange {
    Opened {
        outcome: Outcome,
    },
    /// Llegó la prueba de que sí hablaron: ya no hay nada que recuperar.
    Answered,
    Reopened {
        outcome: Outcome,
    },
}

async fn add_event(
    tx: &mut PgConnection,
    call_id: Uuid,
    at: DateTime<Utc>,
    user_id: Option<Uuid>,
    change: &TaskChange,
) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO task_events (call_id, at, user_id, detail) VALUES ($1, $2, $3, $4)")
        .bind(call_id)
        .bind(at)
        .bind(user_id)
        .bind(Jsonb(change))
        .execute(tx)
        .await?;
    Ok(())
}

/// Se agendó una cita para esta llamada desde la agenda: si su tarea seguía abierta, queda resuelta.
pub async fn booked_elsewhere(
    tx: &mut PgConnection,
    call_id: Uuid,
    user_id: Uuid,
    at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> sqlx::Result<()> {
    let closed = sqlx::query(
        "UPDATE tasks SET status = 'booked', appointment_at = $2, closed_at = $3
         WHERE call_id = $1 AND status = 'open'",
    )
    .bind(call_id)
    .bind(at)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if closed.rows_affected() > 0 {
        let change = TaskChange::Person(Action::Book { at });
        add_event(tx, call_id, now, Some(user_id), &change).await?;
    }
    Ok(())
}

/// Dos llamadas de la misma persona a la vez se tratan una detrás de otra, para que no abran dos tareas.
/// Hay que pedir el turno antes de bloquear ninguna tarea.
pub async fn lock_person(tx: &mut PgConnection, call_id: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended(k.location_id::text || COALESCE(k.contact_id::text, v.caller), 0))
         FROM calls k LEFT JOIN voice_calls v ON v.call_id = k.id
         WHERE k.id = $1 AND COALESCE(k.contact_id::text, v.caller) IS NOT NULL",
    )
    .bind(call_id)
    .execute(tx)
    .await?;
    Ok(())
}

/// La tarea que esa persona ya tiene abierta en la misma sede. De un desconocido solo se sabe el teléfono.
async fn open_task_of_same_person(
    tx: &mut PgConnection,
    call_id: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar(
        "SELECT t.call_id
         FROM calls me
         LEFT JOIN voice_calls mine ON mine.call_id = me.id
         JOIN calls k ON k.location_id = me.location_id AND k.id <> me.id
         JOIN tasks t ON t.call_id = k.id AND t.status = 'open' AND t.kind = 'callback'
         LEFT JOIN voice_calls v ON v.call_id = k.id
         WHERE me.id = $1
           AND (k.contact_id = me.contact_id
                OR me.contact_id IS NULL AND k.contact_id IS NULL AND v.caller = mine.caller)
         ORDER BY t.opened_at, t.call_id LIMIT 1 FOR UPDATE OF t",
    )
    .bind(call_id)
    .fetch_optional(tx)
    .await
}

/// Contestar es tomar: quien contesta a alguien que tenía una llamada por devolver sin dueño se la queda,
/// igual que si hubiera pulsado «Tomar». La que ya es de otra persona no cambia de manos.
pub async fn claim_on_answer(
    tx: &mut PgConnection,
    call: &CallRef,
    user_id: Uuid,
    at: DateTime<Utc>,
) -> sqlx::Result<()> {
    // Solo quien trabaja con los pacientes de esa sede puede tener sus llamadas.
    let works_here: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships
         WHERE user_id = $1 AND organization_id = $2 AND role <> 'marketing'
           AND (location_id IS NULL OR location_id = $3))",
    )
    .bind(user_id)
    .bind(call.organization_id)
    .bind(call.location_id)
    .fetch_one(&mut *tx)
    .await?;
    if !works_here {
        return Ok(());
    }
    lock_person(tx, call.id).await?;
    let Some(task) = open_task_of_same_person(tx, call.id).await? else {
        return Ok(());
    };
    let taken =
        sqlx::query("UPDATE tasks SET assignee_id = $2 WHERE call_id = $1 AND assignee_id IS NULL")
            .bind(task)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    if taken.rows_affected() > 0 {
        let change = TaskChange::Person(Action::Claim);
        add_event(tx, task, at, Some(user_id), &change).await?;
    }
    Ok(())
}

/// Se cerró la tarea principal, pero hay otra llamada perdida sin devolver: ocupa su lugar, con su responsable.
async fn promote_next(tx: &mut PgConnection, closed: Uuid) -> sqlx::Result<()> {
    let next: Option<(Uuid, DateTime<Utc>, Outcome)> = sqlx::query_as(
        "UPDATE tasks t SET status = 'open', closed_at = NULL, part_of = NULL,
                assignee_id = (SELECT assignee_id FROM tasks WHERE call_id = $1)
         FROM calls k
         WHERE k.id = t.call_id AND t.call_id = (
             SELECT call_id FROM tasks WHERE part_of = $1 AND status = 'joined'
             ORDER BY opened_at, call_id LIMIT 1)
         RETURNING t.call_id, t.opened_at, k.outcome",
    )
    .bind(closed)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((next, opened_at, outcome)) = next else {
        return Ok(());
    };
    // La cerrada también queda unida: así no se pierde lo que ya se había hecho.
    sqlx::query("UPDATE tasks SET part_of = $2 WHERE part_of = $1 OR call_id = $1")
        .bind(closed)
        .bind(next)
        .execute(&mut *tx)
        .await?;
    let change = TaskChange::System(SystemChange::Opened { outcome });
    add_event(tx, next, opened_at, None, &change).await
}

/// Ajusta la tarea al resultado de la llamada, en su misma transacción.
/// Nunca borra la tarea, su responsable ni su historial.
pub async fn sync(
    tx: &mut PgConnection,
    call: &CallRef,
    summary: &Summary,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let call_id = call.id;
    let Some(opened_at) = summary.ended_at else {
        return Ok(());
    };
    let outcome = summary.outcome;
    lock_person(tx, call_id).await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM tasks WHERE call_id = $1 FOR UPDATE")
            .bind(call_id)
            .fetch_optional(&mut *tx)
            .await?;
    let status = status.as_deref();

    let Some(kind) = TaskKind::for_outcome(outcome) else {
        if !matches!(status, Some("open" | "joined")) {
            return Ok(());
        }
        sqlx::query("UPDATE tasks SET status = 'answered', closed_at = $2 WHERE call_id = $1")
            .bind(call_id)
            .bind(at)
            .execute(&mut *tx)
            .await?;
        let change = TaskChange::System(SystemChange::Answered);
        add_event(tx, call_id, at, None, &change).await?;
        if status == Some("open") {
            promote_next(tx, call_id).await?;
        }
        return Ok(());
    };

    // Solo se reabre lo que cerró el sistema, no lo que cerró una persona.
    if let Some("open" | "joined" | "booked" | "dismissed") = status {
        sqlx::query(
            "UPDATE tasks SET kind = $2 WHERE call_id = $1 AND status IN ('open', 'joined')",
        )
        .bind(call_id)
        .bind(kind)
        .execute(&mut *tx)
        .await?;
        return Ok(());
    }
    // Comprobar si hablaron es otro trabajo: esa tarea va aparte.
    let lead = match kind {
        TaskKind::Callback => open_task_of_same_person(tx, call_id).await?,
        TaskKind::Review => None,
    };
    // Con la clínica cerrada, el plazo empieza cuando abre.
    let week = hours::load(&mut *tx, call.location_id).await?;
    let due_at = kind.due(week.next_open(opened_at).unwrap_or(opened_at));
    sqlx::query(
        "INSERT INTO tasks (call_id, kind, opened_at, due_at, status, closed_at, part_of)
         VALUES ($1, $2, $3, $4, CASE WHEN $5::uuid IS NULL THEN 'open' ELSE 'joined' END,
                 CASE WHEN $5 IS NOT NULL THEN $6 END, $5)
         ON CONFLICT (call_id) DO UPDATE
         SET kind = excluded.kind, status = excluded.status, closed_at = excluded.closed_at,
             part_of = excluded.part_of",
    )
    .bind(call_id)
    .bind(kind)
    .bind(opened_at)
    .bind(due_at)
    .bind(lead)
    .bind(at)
    .execute(&mut *tx)
    .await?;
    if let Some(lead) = lead {
        // Vuelve a llamar: ya no puede esperar a la fecha que se había apuntado.
        sqlx::query("UPDATE tasks SET due_at = LEAST(due_at, $2) WHERE call_id = $1")
            .bind(lead)
            .bind(due_at)
            .execute(&mut *tx)
            .await?;
        return Ok(());
    }
    let change = TaskChange::System(if status.is_none() {
        SystemChange::Opened { outcome }
    } else {
        SystemChange::Reopened { outcome }
    });
    add_event(tx, call_id, at, None, &change).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct TaskRow {
    call_id: Uuid,
    organization_id: Uuid,
    location_id: Uuid,
    contact_id: Option<Uuid>,
    kind: TaskKind,
    status: String,
    outcome: Outcome,
    location: String,
    contact: Option<String>,
    phone: Option<String>,
    campaign: Option<String>,
    assignee: Option<String>,
    assignee_id: Option<Uuid>,
    opened_at: DateTime<Utc>,
    due_at: DateTime<Utc>,
    first_attempt_at: Option<DateTime<Utc>>,
    contacted_at: Option<DateTime<Utc>>,
    appointment_at: Option<DateTime<Utc>>,
    calls: i64,
    last_call_at: DateTime<Utc>,
    left_message: bool,
    after_hours: bool,
    topic: Option<Topic>,
    voicemails: Jsonb<Vec<Voicemail>>,
    texts: bool,
    in_call_user: Option<Uuid>,
    in_call_with: Option<String>,
}

/// Un mensaje de voz que se puede escuchar.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct Voicemail {
    call_id: Uuid,
    at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct Task {
    call_id: Uuid,
    kind: TaskKind,
    #[schema(value_type = TaskStatus)]
    status: String,
    outcome: Outcome,
    reasons: Vec<Reason>,
    location: String,
    /// Para escribirle. Vacío: no se sabe quién llamó.
    contact_id: Option<Uuid>,
    /// Sin nombre: no se sabe quién llamó.
    contact: Option<String>,
    phone: Option<String>,
    /// La clínica usa los mensajes de texto.
    texts: bool,
    campaign: Option<String>,
    assignee: Option<String>,
    mine: bool,
    /// Quién está hablando ahora mismo con esa persona. Vacío: nadie.
    in_call_with: Option<String>,
    /// Quien habla con ella es quien pregunta.
    in_call_mine: bool,
    /// Esta persona puede soltarla: es suya o dirige la sede.
    can_release: bool,
    opened_at: DateTime<Utc>,
    due_at: DateTime<Utc>,
    appointment_at: Option<DateTime<Utc>>,
    /// Cuántas veces llamó sin que nadie contestara, contando la primera.
    calls: i64,
    last_call_at: DateTime<Utc>,
    /// Lo último que eligió en el menú.
    topic: Option<Topic>,
    /// El más reciente primero.
    voicemails: Vec<Voicemail>,
    /// Segundos desde que se perdió la primera llamada.
    seconds_to_first_attempt: Option<i64>,
    seconds_to_contact: Option<i64>,
}

#[derive(ToSchema)]
#[schema(rename_all = "snake_case")]
#[allow(dead_code, reason = "solo describe los valores en la API")]
enum TaskStatus {
    Open,
    Booked,
    Dismissed,
    /// Sumada a otra tarea abierta de la misma persona.
    Joined,
    /// Cerrada sola: se supo que sí hablaron.
    Answered,
}

impl Task {
    fn new(row: TaskRow, user: &CurrentUser, now: DateTime<Utc>) -> Self {
        let mine = row.assignee_id == Some(user.id);
        let roles = user.roles_with(
            Permission::SeeContacts,
            row.organization_id,
            row.location_id,
        );
        let since_opened = |at: DateTime<Utc>| (at - row.opened_at).num_seconds();
        let reasons = if row.status == "open" {
            reasons(
                row.due_at,
                row.left_message,
                row.calls > 1,
                row.after_hours,
                now,
            )
        } else {
            Vec::new()
        };
        Self {
            reasons,
            mine,
            in_call_mine: row.in_call_user == Some(user.id),
            in_call_with: row.in_call_with,
            can_release: row.status == "open"
                && (mine || row.assignee_id.is_some() && manages(&roles)),
            seconds_to_first_attempt: row.first_attempt_at.map(since_opened),
            seconds_to_contact: row.contacted_at.map(since_opened),
            call_id: row.call_id,
            kind: row.kind,
            status: row.status,
            outcome: row.outcome,
            location: row.location,
            contact_id: row.contact_id,
            contact: row.contact,
            phone: row.phone,
            texts: row.texts,
            campaign: row.campaign,
            assignee: row.assignee,
            opened_at: row.opened_at,
            due_at: row.due_at,
            appointment_at: row.appointment_at,
            calls: row.calls,
            last_call_at: row.last_call_at,
            topic: row.topic,
            voicemails: row.voicemails.0,
        }
    }
}

/// Sin identificador devuelve las abiertas; con él, esa tarea en cualquier estado.
async fn find_tasks(
    connection: &mut PgConnection,
    user: &CurrentUser,
    id: Option<Uuid>,
) -> Result<Vec<Task>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let now = clock::now(connection).await?;
    let rows: Vec<TaskRow> = sqlx::query_as(
        "SELECT t.call_id, k.organization_id, k.location_id, k.contact_id, t.kind, t.status, k.outcome, l.name AS location, c.name AS contact,
                COALESCE(c.phone, v.caller) AS phone, c.campaign, u.name AS assignee, t.assignee_id, t.opened_at, t.due_at,
                t.first_attempt_at, t.contacted_at, t.appointment_at,
                g.calls, g.last_call_at, g.left_message, g.after_hours, g.topic, g.voicemails,
                EXISTS (SELECT 1 FROM location_modules x
                        WHERE x.location_id = k.location_id AND x.module = 'texting') AS texts,
                talk.user_id AS in_call_user, talk.name AS in_call_with
         FROM tasks t
         CROSS JOIN LATERAL (
             SELECT count(*) AS calls, max(j.opened_at) AS last_call_at,
                    bool_or(jk.outcome = 'voicemail') AS left_message, bool_or(jk.after_hours) AS after_hours,
                    (array_agg(jk.topic ORDER BY j.opened_at DESC) FILTER (WHERE jk.topic IS NOT NULL))[1] AS topic,
                    COALESCE(jsonb_agg(jsonb_build_object('call_id', j.call_id, 'at', j.opened_at)
                                       ORDER BY j.opened_at DESC, j.call_id DESC)
                             FILTER (WHERE jv.has_voicemail), '[]') AS voicemails
             FROM tasks j
             JOIN calls jk ON jk.id = j.call_id
             LEFT JOIN voice_calls jv ON jv.call_id = j.call_id
             WHERE j.call_id = t.call_id OR j.part_of = t.call_id AND j.status = 'joined') g
         JOIN calls k ON k.id = t.call_id
         JOIN locations l ON l.id = k.location_id
         LEFT JOIN contacts c ON c.id = k.contact_id
         LEFT JOIN users u ON u.id = t.assignee_id
         LEFT JOIN voice_calls v ON v.call_id = t.call_id
         -- La llamada que alguien del equipo tiene ahora con esa persona: la que contestó o la que marcó.
         LEFT JOIN LATERAL (
             SELECT now.user_id, w.name FROM (
                 SELECT a.user_id, lk.started_at
                 FROM calls lk
                 JOIN call_answers a ON a.call_id = lk.id
                 LEFT JOIN voice_calls lv ON lv.call_id = lk.id
                 WHERE lk.location_id = k.location_id AND lk.ended_at IS NULL AND t.status = 'open'
                   AND (lk.contact_id = k.contact_id
                        OR k.contact_id IS NULL AND lk.contact_id IS NULL AND lv.caller = v.caller)
                 UNION ALL
                 SELECT o.user_id, o.started_at
                 FROM outbound_calls o
                 WHERE o.location_id = k.location_id AND o.ended_at IS NULL AND t.status = 'open'
                   AND o.user_id IS NOT NULL
                   AND (o.contact_id = k.contact_id OR k.contact_id IS NULL AND o.phone = v.caller)) now
             JOIN users w ON w.id = now.user_id
             ORDER BY now.started_at DESC LIMIT 1) talk ON true
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = k.organization_id
               AND (s.location_id IS NULL OR s.location_id = k.location_id))
           AND CASE WHEN $3::uuid IS NULL THEN t.status = 'open' ELSE t.call_id = $3 END",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .bind(id)
    .fetch_all(connection)
    .await?;
    let mut tasks: Vec<Task> = rows
        .into_iter()
        .map(|row| Task::new(row, user, now))
        .collect();
    // La más reciente arriba.
    tasks.sort_by_key(|task| Reverse((task.last_call_at, task.call_id)));
    Ok(tasks)
}

#[derive(Serialize, ToSchema)]
pub struct TaskList {
    /// La hora con la que se calculan los plazos; en la demo no es la real.
    now: DateTime<Utc>,
    tasks: Vec<Task>,
    /// Mensajes de pacientes que nadie ha leído.
    unread: i64,
    /// Faxes recibidos que nadie ha abierto.
    unread_faxes: i64,
}

#[utoipa::path(get, path = "/api/tasks", responses(
    (status = OK, body = TaskList),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn tasks(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<TaskList>, AppError> {
    let mut connection = pool.acquire().await?;
    Ok(Json(TaskList {
        tasks: find_tasks(&mut connection, &user, None).await?,
        now: clock::now(&mut connection).await?,
        unread: texting::unread(&mut connection, &user).await?,
        unread_faxes: fax::unread(&mut connection, &user).await?,
    }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TaskEvent {
    at: DateTime<Utc>,
    /// Sin persona: lo hizo el sistema.
    person: Option<String>,
    #[schema(value_type = TaskChange)]
    change: Jsonb<TaskChange>,
}

/// Otra llamada de la misma persona a la misma sede.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct OtherCall {
    id: Uuid,
    started_at: DateTime<Utc>,
    outcome: Outcome,
}

/// Una llamada que alguien del equipo le hizo desde la aplicación, ya terminada.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct OutboundCall {
    at: DateTime<Utc>,
    /// Sin persona: quien marcó ya no está en la empresa.
    person: Option<String>,
    /// Lo que hablaron. Vacío si no contestaron.
    seconds: Option<i32>,
}

#[derive(Serialize, ToSchema)]
pub struct TaskDetail {
    #[serde(flatten)]
    task: Task,
    history: Vec<TaskEvent>,
    /// Las más recientes primero.
    other_calls: Vec<OtherCall>,
    /// Las más recientes primero.
    outbound_calls: Vec<OutboundCall>,
}

async fn detail(
    connection: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<TaskDetail, AppError> {
    let task = find_tasks(connection, user, Some(id)).await?.pop();
    let task = task.ok_or(AppError::NotFound)?;
    let history = sqlx::query_as(
        "SELECT e.at, u.name AS person, e.detail AS change
         FROM task_events e LEFT JOIN users u ON u.id = e.user_id
         JOIN tasks t ON t.call_id = e.call_id
         WHERE t.call_id = $1 OR t.part_of = $1 AND e.user_id IS NOT NULL
         ORDER BY e.id",
    )
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    // De un desconocido solo se sabe el teléfono.
    let other_calls = sqlx::query_as(
        "SELECT k.id, k.started_at, k.outcome
         FROM calls me
         LEFT JOIN voice_calls mine ON mine.call_id = me.id
         JOIN calls k ON k.location_id = me.location_id AND k.id <> me.id
         LEFT JOIN voice_calls v ON v.call_id = k.id
         WHERE me.id = $1
           AND (k.contact_id = me.contact_id OR me.contact_id IS NULL AND v.caller = mine.caller)
         ORDER BY k.started_at DESC, k.id DESC LIMIT 20",
    )
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    let outbound_calls = sqlx::query_as(
        "SELECT o.started_at AS at, u.name AS person,
                CASE WHEN o.answered_at IS NOT NULL
                     THEN EXTRACT(EPOCH FROM o.ended_at - o.answered_at)::int END AS seconds
         FROM calls me
         LEFT JOIN voice_calls mine ON mine.call_id = me.id
         JOIN outbound_calls o ON o.location_id = me.location_id
         LEFT JOIN users u ON u.id = o.user_id
         WHERE me.id = $1 AND o.ended_at IS NOT NULL
           AND (o.contact_id = me.contact_id OR me.contact_id IS NULL AND o.phone = mine.caller)
         ORDER BY o.started_at DESC, o.id DESC LIMIT 20",
    )
    .bind(id)
    .fetch_all(connection)
    .await?;
    Ok(TaskDetail {
        task,
        history,
        other_calls,
        outbound_calls,
    })
}

#[utoipa::path(get, path = "/api/tasks/{id}", params(("id" = Uuid, Path)), responses(
    (status = OK, body = TaskDetail),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn task(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<TaskDetail>, AppError> {
    let mut connection = pool.acquire().await?;
    let detail = detail(&mut connection, &user, id).await?;
    // De un desconocido no hay ficha.
    if let Some(contact_id) = detail.task.contact_id {
        audit::viewed(&mut connection, user.id, contact_id).await?;
    }
    Ok(Json(detail))
}

#[utoipa::path(post, path = "/api/tasks/{id}/actions", params(("id" = Uuid, Path)),
    request_body = Action, responses(
    (status = OK, body = TaskDetail),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = CONFLICT, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn act(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(action): Json<Action>,
) -> Result<(StatusCode, Json<TaskDetail>), AppError> {
    user.scope(Permission::SeeContacts)?;
    let mut tx = pool.begin().await?;
    // Si dos personas actúan a la vez, la segunda espera y ve lo que hizo la primera.
    let (organization_id, location_id, assignee, open): (Uuid, Uuid, Option<Uuid>, bool) =
        sqlx::query_as(
            "SELECT k.organization_id, k.location_id, t.assignee_id, t.status = 'open'
             FROM tasks t JOIN calls k ON k.id = t.call_id
             WHERE t.call_id = $1 FOR UPDATE OF t",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;
    let roles = user.roles_with(Permission::SeeContacts, organization_id, location_id);
    if roles.is_empty() {
        return Err(AppError::NotFound);
    }
    let actor = Actor {
        id: user.id,
        manages: manages(&roles),
    };
    let now = clock::now(&mut tx).await?;
    check(&action, actor, assignee, open, now)?;

    // Volver a tomar una tarea propia no cambia nada.
    let repeated = action == Action::Claim && assignee == Some(user.id);
    if !repeated {
        apply(&mut tx, id, user.id, &action, now).await?;
        let change = TaskChange::Person(action);
        add_event(&mut tx, id, now, Some(user.id), &change).await?;
    }
    let result = detail(&mut tx, &user, id).await?;
    tx.commit().await?;
    Ok((StatusCode::OK, Json(result)))
}

async fn apply(
    tx: &mut PgConnection,
    id: Uuid,
    user_id: Uuid,
    action: &Action,
    now: DateTime<Utc>,
) -> sqlx::Result<()> {
    let query = match action {
        Action::Claim => {
            sqlx::query("UPDATE tasks SET assignee_id = $2 WHERE call_id = $1")
                .bind(id)
                .bind(user_id)
        }
        Action::Release => {
            sqlx::query("UPDATE tasks SET assignee_id = NULL WHERE call_id = $1").bind(id)
        }
        Action::Attempt { result, .. } => sqlx::query(
            "UPDATE tasks SET first_attempt_at = COALESCE(first_attempt_at, $2),
                 contacted_at = CASE WHEN $3 THEN COALESCE(contacted_at, $2) ELSE contacted_at END
             WHERE call_id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(*result == AttemptResult::Contacted),
        Action::FollowUp { at } => {
            sqlx::query("UPDATE tasks SET due_at = $2 WHERE call_id = $1")
                .bind(id)
                .bind(*at)
        }
        Action::Book { at } => sqlx::query(
            "UPDATE tasks SET status = 'booked', appointment_at = $2, closed_at = $3 WHERE call_id = $1",
        )
        .bind(id)
        .bind(*at)
        .bind(now),
        Action::Dismiss { .. } => {
            sqlx::query("UPDATE tasks SET status = 'dismissed', closed_at = $2 WHERE call_id = $1")
                .bind(id)
                .bind(now)
        }
    };
    query.execute(&mut *tx).await?;
    if let Action::Book { at } = action {
        // Una cita guardada desde la bandeja cuenta en el informe sin tener que etiquetarla.
        reports::add_tag(tx, id, Tag::AppointmentBooked, Some(user_id), now).await?;
        appointments::from_inbox(tx, id, *at, user_id, now).await?;
    }
    Ok(())
}
