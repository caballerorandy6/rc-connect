//! Correos de aviso. Dicen que hay algo que mirar, sin datos de pacientes. La única excepción es el
//! fax adjunto, y solo en la clínica que lo ha pedido en sus ajustes.
//! Aquí se dejan anotados. Salen de verdad solo si el servidor tiene puesta una cuenta de correo
//! (MAIL_URL y MAIL_FROM); sin ella se quedan anotados y no sale ninguno.
//! Los de la demo no salen nunca: se enseñan en «Control de la demo».

use std::time::Duration;

use anyhow::Context;
use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Attachment, Mailbox, MultiPart, SinglePart, header::ContentType},
};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    audio::AudioKey,
    clock,
    error::{AppError, ErrorBody},
    fax, monitoring,
};

const MAX_ADDRESS: usize = 254;
const PAUSE: Duration = Duration::from_secs(15);
/// Tras cinco intentos, cada uno más espaciado, un aviso se da por perdido.
const MAX_ATTEMPTS: i32 = 5;

/// La cuenta por la que salen los avisos.
pub struct Sender {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    /// Con qué se abren los faxes que van adjuntos. Sin ella, esos avisos no salen.
    key: Option<AudioKey>,
}

impl Sender {
    /// «smtps://usuario:clave@servidor» y la dirección que firma los avisos.
    pub fn new(url: &str, from: &str, key: Option<AudioKey>) -> anyhow::Result<Self> {
        Ok(Self {
            transport: AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
                .ok()
                // Sin el texto del error: puede llevar la clave.
                .context("MAIL_URL no es válida")?
                .build(),
            from: from.parse().ok().context("MAIL_FROM no es válida")?,
            key,
        })
    }
}

/// La conexión con el servidor de correo va cifrada sí o sí.
pub fn encrypted(url: &str) -> bool {
    url.starts_with("smtps://")
        || (url.starts_with("smtp://")
            && url
                .split_once('?')
                .is_some_and(|(_, query)| query.split('&').any(|part| part == "tls=required")))
}

/// Envía sin parar lo que haya anotado.
pub async fn follow(pool: PgPool, sender: Sender) {
    loop {
        if let Err(error) = send_pending(&pool, &sender).await {
            tracing::warn!(?error, "no se pudieron enviar los avisos");
            monitoring::report("correo", &monitoring::name_of(&error));
        }
        tokio::time::sleep(PAUSE).await;
    }
}

/// Envía los avisos que esperan y dice cuántos salieron. El que falla se reintenta más tarde.
pub async fn send_pending(pool: &PgPool, sender: &Sender) -> anyhow::Result<usize> {
    type Waiting = (i64, String, String, String, Option<Uuid>, Option<Vec<u8>>);
    let waiting: Vec<Waiting> = sqlx::query_as(
        "SELECT e.id, e.recipient, e.subject, e.body, e.fax_id, f.sealed
         FROM emails e JOIN organizations o ON o.id = e.organization_id
         LEFT JOIN faxes f ON f.id = e.fax_id
         WHERE e.sent_at IS NULL AND NOT o.is_demo AND e.attempts < $1
           AND e.queued_at > now() - interval '1 day'
           AND (e.tried_at IS NULL OR e.tried_at < now() - e.attempts * interval '5 minutes')
         ORDER BY e.id LIMIT 20",
    )
    .bind(MAX_ATTEMPTS)
    .fetch_all(pool)
    .await?;
    let mut sent = 0;
    for (id, recipient, subject, body, fax_id, sealed) in waiting {
        // Un aviso que promete el documento no sale sin él.
        let document = match (fax_id, sealed, &sender.key) {
            (None, ..) => Some(None),
            (Some(fax_id), Some(sealed), Some(key)) => {
                key.open(&fax::sealed_name(fax_id), &sealed).ok().map(Some)
            }
            _ => None,
        };
        let letter = document
            .and_then(|document| message(&sender.from, &recipient, &subject, body, document));
        let delivered = match letter {
            Some(message) => sender.transport.send(message).await.is_ok(),
            None => false,
        };
        if delivered {
            sent += 1;
            sqlx::query("UPDATE emails SET sent_at = now() WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?;
        } else {
            // Sin la dirección ni el motivo: el registro no guarda a quién se escribe.
            tracing::warn!(id, "un aviso no salió");
            sqlx::query(
                "UPDATE emails SET attempts = attempts + 1, tried_at = now() WHERE id = $1",
            )
            .bind(id)
            .execute(pool)
            .await?;
        }
    }
    Ok(sent)
}

fn message(
    from: &Mailbox,
    recipient: &str,
    subject: &str,
    body: String,
    document: Option<Vec<u8>>,
) -> Option<Message> {
    let letter = Message::builder()
        .from(from.clone())
        .to(recipient.parse().ok()?)
        .subject(subject);
    match document {
        None => letter.header(ContentType::TEXT_PLAIN).body(body),
        Some(document) => letter.multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(body))
                .singlepart(
                    Attachment::new("fax.pdf".into())
                        .body(document, ContentType::parse("application/pdf").ok()?),
                ),
        ),
    }
    .ok()
}

/// Una dirección con pinta de correo. Que exista solo se sabe al enviar.
pub fn address(text: &str) -> Option<&str> {
    let text = text.trim();
    let (name, domain) = text.split_once('@')?;
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|letter| letter.is_ascii_graphic() && !"@,;<>\"()".contains(letter))
    };
    (text.len() <= MAX_ADDRESS
        && plain(name)
        && plain(domain)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.'))
    .then_some(text)
}

pub async fn queue(
    tx: &mut PgConnection,
    organization_id: Uuid,
    recipient: &str,
    subject: &str,
    body: &str,
) -> sqlx::Result<()> {
    queue_with_fax(tx, organization_id, recipient, subject, body, None).await
}

/// Un aviso que, al salir, lleva adjunto ese fax.
pub async fn queue_with_fax(
    tx: &mut PgConnection,
    organization_id: Uuid,
    recipient: &str,
    subject: &str,
    body: &str,
    fax_id: Option<Uuid>,
) -> sqlx::Result<()> {
    let now = clock::now(tx).await?;
    sqlx::query(
        "INSERT INTO emails (organization_id, recipient, subject, body, at, fax_id)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(organization_id)
    .bind(recipient)
    .bind(subject)
    .bind(body)
    .bind(now)
    .bind(fax_id)
    .execute(tx)
    .await?;
    Ok(())
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Email {
    id: i64,
    recipient: String,
    subject: String,
    body: String,
    at: DateTime<Utc>,
}

/// Los avisos que habrían salido, con el último arriba.
#[utoipa::path(get, path = "/api/demo/emails", responses(
    (status = OK, body = Vec<Email>),
    (status = INTERNAL_SERVER_ERROR, body = ErrorBody),
))]
pub async fn demo_emails(State(pool): State<PgPool>) -> Result<Json<Vec<Email>>, AppError> {
    Ok(Json(
        sqlx::query_as(
            "SELECT e.id, e.recipient, e.subject, e.body, e.at
             FROM emails e JOIN organizations o ON o.id = e.organization_id
             WHERE o.is_demo ORDER BY e.id DESC LIMIT 20",
        )
        .fetch_all(&pool)
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_vale_una_conexion_cifrada() {
        for url in [
            "smtps://u:c@correo.example",
            "smtp://u:c@correo.example:587?tls=required",
        ] {
            assert!(encrypted(url), "{url}");
        }
        for url in [
            "smtp://u:c@correo.example",
            "smtp://u:c@correo.example?tls=opportunistic",
            "correo.example",
        ] {
            assert!(!encrypted(url), "{url}");
        }
    }

    #[test]
    fn reconoce_una_direccion_de_correo() {
        assert_eq!(
            address(" recepcion@demo.example "),
            Some("recepcion@demo.example")
        );
        for text in [
            "",
            "recepcion",
            "@demo.example",
            "a@b",
            "a@.example",
            "a@demo.",
            "a b@demo.example",
            "a@demo.example, otro@demo.example",
            "a@@demo.example",
        ] {
            assert_eq!(address(text), None, "{text}");
        }
        assert_eq!(address(&format!("{}@demo.example", "a".repeat(250))), None);
    }
}
