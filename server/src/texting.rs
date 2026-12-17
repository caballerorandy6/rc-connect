//! Mensajes de texto con los pacientes. La demo los guarda, pero no los envía: solo
//! aparecen en el teléfono inventado del paciente.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::Permission,
    audit,
    auth::CurrentUser,
    clock,
    error::{AppError, ErrorBody},
};

const MAX_TEXT: usize = 480;
/// El teléfono desde el que llama y escribe el paciente de la demo.
const DEMO_PHONE: &str = "+17135550100";

#[derive(Debug, PartialEq, Eq)]
enum Wish {
    Stop,
    Start,
}

/// Quien contesta solo con una de estas palabras pide dejar de recibir mensajes, o volver a recibirlos.
fn wish(text: &str) -> Option<Wish> {
    let word = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    match word.as_str() {
        "stop" | "unsubscribe" | "cancel" | "end" | "quit" | "alto" | "baja" | "parar" => {
            Some(Wish::Stop)
        }
        "start" | "unstop" | "alta" => Some(Wish::Start),
        _ => None,
    }
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Conversation {
    contact_id: Uuid,
    contact: String,
    phone: String,
    location: String,
    last_text: String,
    last_at: DateTime<Utc>,
    /// El último lo escribió el paciente.
    last_incoming: bool,
    unread: i64,
}

#[utoipa::path(get, path = "/api/conversations", responses(
    (status = OK, body = Vec<Conversation>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn conversations(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Conversation>>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let list = sqlx::query_as(
        "SELECT c.id AS contact_id, c.name AS contact, c.phone, l.name AS location,
                m.body AS last_text, m.at AS last_at, m.sent_by IS NULL AS last_incoming,
                (SELECT count(*) FROM messages u
                 WHERE u.contact_id = c.id AND u.sent_by IS NULL AND NOT u.is_read) AS unread
         FROM contacts c
         JOIN locations l ON l.id = c.location_id
         CROSS JOIN LATERAL (
             SELECT * FROM messages WHERE contact_id = c.id ORDER BY id DESC LIMIT 1) m
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = c.organization_id
               AND (s.location_id IS NULL OR s.location_id = c.location_id))
         ORDER BY m.id DESC LIMIT 200",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(list))
}

/// Cuántos mensajes de pacientes no ha leído nadie.
pub async fn unread(connection: &mut PgConnection, user: &CurrentUser) -> Result<i64, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM messages m
         WHERE m.sent_by IS NULL AND NOT m.is_read AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = m.organization_id
               AND (s.location_id IS NULL OR s.location_id = m.location_id))",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_one(connection)
    .await?)
}

#[derive(sqlx::FromRow)]
struct Recipient {
    organization_id: Uuid,
    location_id: Uuid,
    no_texts: bool,
}

async fn recipient(
    connection: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<Recipient, AppError> {
    let found: Recipient = sqlx::query_as(
        "SELECT organization_id, location_id, no_texts FROM contacts WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(connection)
    .await?
    .ok_or(AppError::NotFound)?;
    if user
        .roles_with(
            Permission::SeeContacts,
            found.organization_id,
            found.location_id,
        )
        .is_empty()
    {
        return Err(AppError::NotFound);
    }
    Ok(found)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TextMessage {
    id: i64,
    body: String,
    at: DateTime<Utc>,
    /// Quién lo escribió en la clínica. Vacío: el paciente.
    person: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct Thread {
    /// Pidió no recibir mensajes.
    no_texts: bool,
    /// Del más antiguo al más reciente.
    messages: Vec<TextMessage>,
}

async fn load(connection: &mut PgConnection, contact_id: Uuid) -> sqlx::Result<Vec<TextMessage>> {
    sqlx::query_as(
        "SELECT * FROM (
             SELECT m.id, m.body, m.at, u.name AS person
             FROM messages m LEFT JOIN users u ON u.id = m.sent_by
             WHERE m.contact_id = $1 ORDER BY m.id DESC LIMIT 200) last
         ORDER BY id",
    )
    .bind(contact_id)
    .fetch_all(connection)
    .await
}

/// Abrir la conversación marca como leído lo que se entrega.
#[utoipa::path(post, path = "/api/contacts/{id}/messages/open", params(("id" = Uuid, Path)), responses(
    (status = OK, body = Thread),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn open_thread(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Thread>, AppError> {
    let mut tx = pool.begin().await?;
    let Recipient { no_texts, .. } = recipient(&mut tx, &user, id).await?;
    let messages = load(&mut tx, id).await?;
    sqlx::query(
        "UPDATE messages SET is_read = true WHERE contact_id = $1 AND sent_by IS NULL AND NOT is_read",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    audit::viewed(&mut tx, user.id, id).await?;
    tx.commit().await?;
    Ok(Json(Thread { no_texts, messages }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewMessage {
    #[schema(min_length = 1, max_length = 480)]
    body: String,
}

impl NewMessage {
    fn text(&self) -> Result<&str, AppError> {
        let text = self.body.trim();
        if text.is_empty() || text.chars().count() > MAX_TEXT || text.contains('\0') {
            return Err(AppError::Invalid("el mensaje va de 1 a 480 caracteres"));
        }
        Ok(text)
    }
}

#[utoipa::path(post, path = "/api/contacts/{id}/messages", params(("id" = Uuid, Path)),
    request_body = NewMessage, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn write(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, AppError> {
    let mut tx = pool.begin().await?;
    let to = recipient(&mut tx, &user, id).await?;
    let text = message.text()?;
    if to.no_texts {
        return Err(AppError::Invalid("esta persona pidió no recibir mensajes"));
    }
    insert(&mut tx, &to, id, Some(user.id), text).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn insert(
    tx: &mut PgConnection,
    to: &Recipient,
    contact_id: Uuid,
    sent_by: Option<Uuid>,
    text: &str,
) -> sqlx::Result<()> {
    let now = clock::now(tx).await?;
    sqlx::query(
        "INSERT INTO messages (organization_id, location_id, contact_id, sent_by, body, at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(to.organization_id)
    .bind(to.location_id)
    .bind(contact_id)
    .bind(sent_by)
    .bind(text)
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

async fn demo_patient(connection: &mut PgConnection) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "SELECT c.id FROM contacts c JOIN organizations o ON o.id = c.organization_id
         WHERE o.is_demo AND c.phone = $1 ORDER BY c.id LIMIT 1",
    )
    .bind(DEMO_PHONE)
    .fetch_optional(connection)
    .await?
    .ok_or(AppError::NotFound)
}

/// Lo que se ve en el teléfono inventado del paciente.
#[utoipa::path(get, path = "/api/demo/texts", responses(
    (status = OK, body = Vec<TextMessage>),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn demo_texts(State(pool): State<PgPool>) -> Result<Json<Vec<TextMessage>>, AppError> {
    let mut connection = pool.acquire().await?;
    let id = demo_patient(&mut connection).await?;
    Ok(Json(load(&mut connection, id).await?))
}

/// El paciente inventado escribe a la clínica.
#[utoipa::path(post, path = "/api/demo/texts", request_body = NewMessage, responses(
    (status = NO_CONTENT),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn demo_reply(
    State(pool): State<PgPool>,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, AppError> {
    let text = message.text()?;
    let mut tx = pool.begin().await?;
    let id = demo_patient(&mut tx).await?;
    receive(&mut tx, id, text).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn receive(tx: &mut PgConnection, contact_id: Uuid, text: &str) -> sqlx::Result<()> {
    let from: Recipient = sqlx::query_as(
        "SELECT organization_id, location_id, no_texts FROM contacts WHERE id = $1 FOR UPDATE",
    )
    .bind(contact_id)
    .fetch_one(&mut *tx)
    .await?;
    insert(tx, &from, contact_id, None, text).await?;
    if let Some(wish) = wish(text) {
        sqlx::query("UPDATE contacts SET no_texts = $2 WHERE id = $1")
            .bind(contact_id)
            .bind(wish == Wish::Stop)
            .execute(tx)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_una_palabra_suelta_cambia_lo_que_quiere_recibir() {
        for text in ["STOP", " alto. ", "Baja", "unsubscribe!"] {
            assert_eq!(wish(text), Some(Wish::Stop), "{text}");
        }
        assert_eq!(wish("Start"), Some(Wish::Start));
        for text in [
            "",
            "¿Puedo cancelar la cita del lunes?",
            "stop by at 5",
            "sí",
        ] {
            assert_eq!(wish(text), None, "{text}");
        }
    }
}
