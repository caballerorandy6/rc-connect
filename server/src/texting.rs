//! Mensajes de texto con los pacientes. Cada clínica escribe desde su número, y solo cuando las
//! operadoras han aprobado su registro. La demo los guarda pero no los envía: solo aparecen en
//! el teléfono inventado del paciente.

use anyhow::Context;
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
    awssms::{AwsSms, Event},
    carriers::{Delivery, SmsCarrier, SmsOutcome},
    clock,
    error::{AppError, ErrorBody},
    monitoring,
    routes::AppState,
};

pub const MAX_TEXT: usize = 480;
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
    /// El último salió solo, tras una llamada perdida.
    last_automatic: bool,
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
                m.body AS last_text, m.at AS last_at, m.status = 'received' AS last_incoming,
                m.automatic AS last_automatic,
                (SELECT count(*) FROM messages u
                 WHERE u.contact_id = c.id AND u.sent_by IS NULL AND NOT u.automatic AND NOT u.is_read) AS unread
         FROM contacts c
         JOIN locations l ON l.id = c.location_id
         CROSS JOIN LATERAL (
             SELECT * FROM messages WHERE contact_id = c.id ORDER BY id DESC LIMIT 1) m
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = c.organization_id
               AND (s.location_id IS NULL OR s.location_id = c.location_id))
           AND EXISTS (
             SELECT 1 FROM location_modules x
             WHERE x.location_id = c.location_id AND x.module = 'texting')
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
         WHERE m.sent_by IS NULL AND NOT m.automatic AND NOT m.is_read
           AND EXISTS (
             SELECT 1 FROM location_modules x
             WHERE x.location_id = m.location_id AND x.module = 'texting')
           AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = m.organization_id
               AND (s.location_id IS NULL OR s.location_id = m.location_id))",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_one(connection)
    .await?)
}

/// En qué punto está el registro de la clínica ante las operadoras (10DLC).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum SmsRegistration {
    /// Sin empezar.
    None,
    /// Enviado; las operadoras todavía no han contestado.
    Pending,
    Approved,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum TextStatus {
    /// Lo escribió el paciente.
    Received,
    /// Entregado al proveedor; todavía no se sabe si llegó.
    Sending,
    Delivered,
    /// El teléfono no lo aceptó: un fijo, un número que ya no existe…
    Failed,
}

#[derive(sqlx::FromRow)]
struct Recipient {
    organization_id: Uuid,
    location_id: Uuid,
    no_texts: bool,
    phone: String,
    /// El número desde el que escribe la clínica.
    sms_number: Option<String>,
    sms_registration: SmsRegistration,
    /// Una clínica inventada: lo suyo no sale nunca por un proveedor de verdad.
    is_demo: bool,
}

impl Recipient {
    /// Sin número o sin la aprobación de las operadoras, la clínica recibe pero no envía.
    fn sender(&self) -> Option<&str> {
        sender(self.sms_number.as_deref(), self.sms_registration)
    }
}

/// El número desde el que puede escribir una clínica, si puede.
pub fn sender(number: Option<&str>, registration: SmsRegistration) -> Option<&str> {
    number.filter(|_| registration == SmsRegistration::Approved)
}

/// Un contacto de una clínica que usa los mensajes. Sin ellos, es como si no existiera.
async fn texter(connection: &mut PgConnection, id: Uuid) -> Result<Recipient, AppError> {
    sqlx::query_as(
        "SELECT c.organization_id, c.location_id, c.no_texts, c.phone, l.sms_number, l.sms_registration,
                o.is_demo
         FROM contacts c JOIN locations l ON l.id = c.location_id
         JOIN organizations o ON o.id = c.organization_id
         WHERE c.id = $1 AND EXISTS (
             SELECT 1 FROM location_modules x
             WHERE x.location_id = c.location_id AND x.module = 'texting')
         FOR UPDATE OF c",
    )
    .bind(id)
    .fetch_optional(connection)
    .await?
    .ok_or(AppError::NotFound)
}

async fn recipient(
    connection: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<Recipient, AppError> {
    let found = texter(connection, id).await?;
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
    /// Quién lo escribió en la clínica. Vacío: el paciente, o nadie si es automático.
    person: Option<String>,
    /// Salió solo, tras una llamada perdida.
    automatic: bool,
    status: TextStatus,
}

#[derive(Serialize, ToSchema)]
pub struct Thread {
    /// Pidió no recibir mensajes.
    no_texts: bool,
    /// La clínica tiene número y la aprobación de las operadoras para escribir.
    can_send: bool,
    /// Del más antiguo al más reciente.
    messages: Vec<TextMessage>,
}

async fn load(connection: &mut PgConnection, contact_id: Uuid) -> sqlx::Result<Vec<TextMessage>> {
    sqlx::query_as(
        "SELECT * FROM (
             SELECT m.id, m.body, m.at, u.name AS person, m.automatic, m.status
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
    let to = recipient(&mut tx, &user, id).await?;
    let messages = load(&mut tx, id).await?;
    sqlx::query(
        "UPDATE messages SET is_read = true
         WHERE contact_id = $1 AND sent_by IS NULL AND NOT automatic AND NOT is_read",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    audit::viewed(&mut tx, user.id, id).await?;
    tx.commit().await?;
    Ok(Json(Thread {
        no_texts: to.no_texts,
        can_send: to.sender().is_some(),
        messages,
    }))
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
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, AppError> {
    let mut tx = state.pool.begin().await?;
    let to = recipient(&mut tx, &user, id).await?;
    let text = message.text()?;
    if to.no_texts {
        return Err(AppError::Invalid("esta persona pidió no recibir mensajes"));
    }
    let Some(from) = to.sender() else {
        return Err(AppError::Invalid(
            "esta clínica todavía no puede enviar mensajes: falta su registro ante las operadoras",
        ));
    };
    let message_id = insert(&mut tx, &to, id, Author::Person(user.id), text, None).await?;
    // Queda guardado antes de salir: si el proveedor falla, el intento no se pierde.
    tx.commit().await?;
    let outgoing = Outgoing {
        message_id,
        from: from.to_owned(),
        to: to.phone.clone(),
        text: text.to_owned(),
        is_demo: to.is_demo,
    };
    deliver(&state.pool, &state.sms, &outgoing).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Un mensaje ya guardado que falta entregar al proveedor.
pub struct Outgoing {
    message_id: i64,
    from: String,
    to: String,
    text: String,
    is_demo: bool,
}

/// Guarda el mensaje que sale solo. Lo envía después `deliver`, con todo ya confirmado.
pub async fn automatic(
    tx: &mut PgConnection,
    contact_id: Uuid,
    phone: &str,
    text: &str,
) -> anyhow::Result<Outgoing> {
    let to = texter(tx, contact_id).await?;
    let from = to.sender().context("la clínica no puede enviar mensajes")?;
    let message_id = insert(tx, &to, contact_id, Author::Nobody, text, None).await?;
    Ok(Outgoing {
        message_id,
        from: from.to_owned(),
        to: phone.to_owned(),
        text: text.to_owned(),
        is_demo: to.is_demo,
    })
}

/// Entrega un mensaje al proveedor y anota qué fue de él.
pub async fn deliver(pool: &PgPool, carrier: &SmsCarrier, message: &Outgoing) -> sqlx::Result<()> {
    let (from, to, text) = (&message.from, &message.to, &message.text);
    // Lo de la demo no sale nunca, y lo de una clínica de verdad no se da por enviado sin proveedor.
    let outcome = match (carrier, message.is_demo) {
        (_, true) => SmsCarrier::Demo.send(from, to, text).await,
        (SmsCarrier::Demo, false) => Err(anyhow::anyhow!("no hay proveedor de mensajes")),
        (carrier, false) => carrier.send(from, to, text).await,
    };
    let (status, carrier_ref) = match outcome {
        Ok(SmsOutcome::Done(Delivery::Sent)) => (TextStatus::Delivered, None),
        Ok(SmsOutcome::Done(Delivery::Failed)) => (TextStatus::Failed, None),
        Ok(SmsOutcome::Queued(reference)) => (TextStatus::Sending, Some(reference)),
        Err(error) => {
            tracing::error!(?error, "el proveedor de mensajes no respondió");
            monitoring::report("mensajes", &monitoring::name_of(&error));
            (TextStatus::Failed, None)
        }
    };
    sqlx::query("UPDATE messages SET status = $2, carrier_ref = $3 WHERE id = $1")
        .bind(message.message_id)
        .bind(status)
        .bind(carrier_ref)
        .execute(pool)
        .await?;
    Ok(())
}

/// Quién escribe un mensaje.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Author {
    Patient,
    Person(Uuid),
    /// Sale solo.
    Nobody,
}

async fn insert(
    tx: &mut PgConnection,
    to: &Recipient,
    contact_id: Uuid,
    author: Author,
    text: &str,
    carrier_ref: Option<&str>,
) -> sqlx::Result<i64> {
    let now = clock::now(tx).await?;
    sqlx::query_scalar(
        "INSERT INTO messages (organization_id, location_id, contact_id, sent_by, body, at, shift, status, carrier_ref,
                               automatic)
         VALUES ($1, $2, $3, $4, $5, $6, $6 - now(), $7, $8, $9) RETURNING id",
    )
    .bind(to.organization_id)
    .bind(to.location_id)
    .bind(contact_id)
    .bind(match author {
        Author::Person(id) => Some(id),
        Author::Patient | Author::Nobody => None,
    })
    .bind(text)
    .bind(now)
    .bind(if author == Author::Patient {
        TextStatus::Received
    } else {
        TextStatus::Sending
    })
    .bind(carrier_ref)
    .bind(author == Author::Nobody)
    .fetch_one(tx)
    .await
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
    let mut texts = load(&mut connection, id).await?;
    // Lo que no se entregó nunca llegó a su teléfono.
    texts.retain(|text| text.status != TextStatus::Failed);
    Ok(Json(texts))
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
    // Llega por el número de su clínica, como llegará de verdad.
    let dialed = texter(&mut tx, id)
        .await?
        .sms_number
        .ok_or(AppError::NotFound)?;
    if !receive(&mut tx, &dialed, DEMO_PHONE, text, None).await? {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Alguien de quien solo se sabe el teléfono: hace de nombre hasta que recepción sepa quién es.
pub async fn add_contact(
    tx: &mut PgConnection,
    organization_id: Uuid,
    location_id: Uuid,
    phone: &str,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO contacts (id, organization_id, location_id, name, phone)
         VALUES (gen_random_uuid(), $1, $2, $3, $3) RETURNING id",
    )
    .bind(organization_id)
    .bind(location_id)
    .bind(phone)
    .fetch_one(tx)
    .await
}

/// Lo que llega por la línea a un número de la aplicación. Devuelve falso si ese número no es de
/// ninguna clínica que use los mensajes. Quien escribe sin estar en los contactos queda apuntado
/// con su teléfono por nombre: recepción sabrá quién es al leerlo.
pub async fn receive(
    tx: &mut PgConnection,
    dialed: &str,
    from: &str,
    text: &str,
    carrier_ref: Option<&str>,
) -> Result<bool, AppError> {
    let location: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.organization_id, l.id FROM locations l
         WHERE l.sms_number = $1 AND EXISTS (
             SELECT 1 FROM location_modules x
             WHERE x.location_id = l.id AND x.module = 'texting')",
    )
    .bind(dialed)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((organization_id, location_id)) = location else {
        return Ok(false);
    };
    let known: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM contacts WHERE location_id = $1 AND phone = $2 ORDER BY id LIMIT 1",
    )
    .bind(location_id)
    .bind(from)
    .fetch_optional(&mut *tx)
    .await?;
    let contact_id = match known {
        Some(id) => id,
        None => add_contact(tx, organization_id, location_id, from).await?,
    };
    let from = texter(tx, contact_id).await?;
    insert(tx, &from, contact_id, Author::Patient, text, carrier_ref).await?;
    if let Some(wish) = wish(text) {
        sqlx::query("UPDATE contacts SET no_texts = $2 WHERE id = $1")
            .bind(contact_id)
            .bind(wish == Wish::Stop)
            .execute(tx)
            .await?;
    }
    Ok(true)
}

/// Cada cuánto se mira la cola del proveedor.
const PAUSE: std::time::Duration = std::time::Duration::from_secs(20);

/// Mientras el servidor esté en marcha: guarda lo que escriben los pacientes y anota qué fue de cada envío.
pub async fn follow(pool: PgPool, carrier: SmsCarrier) {
    let SmsCarrier::Aws(aws) = carrier else {
        return;
    };
    loop {
        if let Err(error) = sync(&pool, &aws).await {
            tracing::warn!(
                ?error,
                "no se pudo poner al día los mensajes con el proveedor"
            );
            monitoring::report("mensajes", &monitoring::name_of(&error));
        }
        tokio::time::sleep(PAUSE).await;
    }
}

/// Una pasada: vacía la cola del proveedor. Devuelve cuántas cosas atendió.
pub async fn sync(pool: &PgPool, aws: &std::sync::Arc<AwsSms>) -> anyhow::Result<usize> {
    let mut handled = 0;
    // Con tope, por si alguien llena la cola: lo demás espera a la siguiente pasada.
    for _ in 0..20 {
        let batch = aws.waiting().await?;
        if batch.is_empty() {
            break;
        }
        for queued in batch {
            match &queued.event {
                Event::Incoming { id, from, to, text } => {
                    let mut tx = pool.begin().await?;
                    // Si se cortó justo después de guardarlo, ya está aquí: solo falta quitarlo de la cola.
                    let known: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM messages WHERE carrier_ref = $1)",
                    )
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
                    if !known {
                        match receive(&mut tx, to, from, text, Some(id)).await {
                            Ok(true) => tx.commit().await?,
                            // De un número que no es de ninguna clínica: no se guarda.
                            Ok(false) => tracing::warn!(
                                "llegó un mensaje a un número que no es de ninguna clínica"
                            ),
                            Err(error) => {
                                anyhow::bail!("no se pudo guardar un mensaje recibido: {error}")
                            }
                        }
                    }
                }
                Event::Outcome { message, delivery } => {
                    let status = match delivery {
                        Delivery::Sent => TextStatus::Delivered,
                        Delivery::Failed => TextStatus::Failed,
                    };
                    // Un «entregado» que llega después de un fallo provisional manda; al revés, no.
                    sqlx::query(
                        "UPDATE messages SET status = $2
                         WHERE carrier_ref = $1 AND status NOT IN ('received', 'delivered')",
                    )
                    .bind(message)
                    .bind(status)
                    .execute(pool)
                    .await?;
                }
                Event::Other => {}
            }
            aws.done(&queued).await?;
            handled += 1;
        }
    }
    Ok(handled)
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
