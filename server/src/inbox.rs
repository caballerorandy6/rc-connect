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
    auth::CurrentUser,
    calls::{Outcome, Summary},
    clock,
    error::{AppError, ErrorBody},
    tasks::{Action, Actor, AttemptResult, Reason, TaskKind, check, reasons},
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

/// Ajusta la tarea al resultado de la llamada, en su misma transacción.
/// Nunca borra la tarea, su responsable ni su historial.
pub async fn sync(
    tx: &mut PgConnection,
    call_id: Uuid,
    summary: &Summary,
    at: DateTime<Utc>,
) -> sqlx::Result<()> {
    let Some(opened_at) = summary.ended_at else {
        return Ok(());
    };
    let outcome = summary.outcome;
    let Some(kind) = TaskKind::for_outcome(outcome) else {
        let closed = sqlx::query(
            "UPDATE tasks SET status = 'answered', closed_at = $2 WHERE call_id = $1 AND status = 'open'",
        )
        .bind(call_id)
        .bind(at)
        .execute(&mut *tx)
        .await?;
        if closed.rows_affected() > 0 {
            let change = TaskChange::System(SystemChange::Answered);
            add_event(tx, call_id, at, None, &change).await?;
        }
        return Ok(());
    };

    let opened = sqlx::query(
        "INSERT INTO tasks (call_id, kind, opened_at, due_at) VALUES ($1, $2, $3, $4)
         ON CONFLICT (call_id) DO NOTHING",
    )
    .bind(call_id)
    .bind(kind)
    .bind(opened_at)
    .bind(kind.due(opened_at))
    .execute(&mut *tx)
    .await?;
    if opened.rows_affected() > 0 {
        let change = TaskChange::System(SystemChange::Opened { outcome });
        return add_event(tx, call_id, at, None, &change).await;
    }
    sqlx::query("UPDATE tasks SET kind = $2 WHERE call_id = $1 AND status = 'open' AND kind <> $2")
        .bind(call_id)
        .bind(kind)
        .execute(&mut *tx)
        .await?;
    // Solo se reabre lo que cerró el sistema, no lo que cerró una persona.
    let reopened = sqlx::query(
        "UPDATE tasks SET status = 'open', closed_at = NULL, kind = $2 WHERE call_id = $1 AND status = 'answered'",
    )
    .bind(call_id)
    .bind(kind)
    .execute(&mut *tx)
    .await?;
    if reopened.rows_affected() > 0 {
        let change = TaskChange::System(SystemChange::Reopened { outcome });
        add_event(tx, call_id, at, None, &change).await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct TaskRow {
    call_id: Uuid,
    organization_id: Uuid,
    location_id: Uuid,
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
    called_again: bool,
    has_voicemail: bool,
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
    /// Sin nombre: no se sabe quién llamó.
    contact: Option<String>,
    phone: Option<String>,
    campaign: Option<String>,
    assignee: Option<String>,
    mine: bool,
    /// Esta persona puede soltarla: es suya o dirige la sede.
    can_release: bool,
    opened_at: DateTime<Utc>,
    due_at: DateTime<Utc>,
    appointment_at: Option<DateTime<Utc>>,
    /// Hay un mensaje de voz que se puede escuchar.
    has_voicemail: bool,
    /// Segundos desde que se perdió la llamada.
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
            reasons(row.due_at, row.outcome, row.called_again, now)
        } else {
            Vec::new()
        };
        Self {
            reasons,
            mine,
            can_release: row.status == "open"
                && (mine || row.assignee_id.is_some() && manages(&roles)),
            seconds_to_first_attempt: row.first_attempt_at.map(since_opened),
            seconds_to_contact: row.contacted_at.map(since_opened),
            call_id: row.call_id,
            kind: row.kind,
            status: row.status,
            outcome: row.outcome,
            location: row.location,
            contact: row.contact,
            phone: row.phone,
            campaign: row.campaign,
            assignee: row.assignee,
            opened_at: row.opened_at,
            due_at: row.due_at,
            appointment_at: row.appointment_at,
            has_voicemail: row.has_voicemail,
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
        "SELECT t.call_id, k.organization_id, k.location_id, t.kind, t.status, k.outcome, l.name AS location, c.name AS contact,
                COALESCE(c.phone, v.caller) AS phone, c.campaign, u.name AS assignee, t.assignee_id, t.opened_at, t.due_at,
                t.first_attempt_at, t.contacted_at, t.appointment_at,
                COALESCE(v.has_voicemail, false) AS has_voicemail,
                EXISTS (SELECT 1 FROM tasks t2 JOIN calls k2 ON k2.id = t2.call_id
                        WHERE t2.status = 'open' AND t2.call_id <> t.call_id
                          AND k2.contact_id = k.contact_id) AS called_again
         FROM tasks t
         JOIN calls k ON k.id = t.call_id
         JOIN locations l ON l.id = k.location_id
         LEFT JOIN contacts c ON c.id = k.contact_id
         LEFT JOIN users u ON u.id = t.assignee_id
         LEFT JOIN voice_calls v ON v.call_id = t.call_id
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
    tasks.sort_by_key(|task| Reverse((task.opened_at, task.call_id)));
    Ok(tasks)
}

#[derive(Serialize, ToSchema)]
pub struct TaskList {
    /// La hora con la que se calculan los plazos; en la demo no es la real.
    now: DateTime<Utc>,
    tasks: Vec<Task>,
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

#[derive(Serialize, ToSchema)]
pub struct TaskDetail {
    #[serde(flatten)]
    task: Task,
    history: Vec<TaskEvent>,
    /// Las más recientes primero.
    other_calls: Vec<OtherCall>,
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
         WHERE e.call_id = $1 ORDER BY e.id",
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
    .fetch_all(connection)
    .await?;
    Ok(TaskDetail {
        task,
        history,
        other_calls,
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
    Ok(Json(detail(&mut connection, &user, id).await?))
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
    query.execute(tx).await?;
    Ok(())
}
