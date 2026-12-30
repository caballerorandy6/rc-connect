//! El mensaje de texto que sale solo cuando alguien llama y nadie le atiende.
//!
//! No forma parte de la llamada: un repaso aparte mira las que acaban de terminar, decide una sola vez
//! por cada una y entonces envía. Si el proveedor falla, la llamada y su tarea siguen igual.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    carriers::SmsCarrier,
    clock, inbox, monitoring, numbers,
    texting::{self, SmsRegistration},
};

/// Pasado este rato ya no se escribe: la aplicación estuvo parada o el aviso llegó tarde.
const MAX_AGE: TimeDelta = TimeDelta::minutes(15);

/// Por qué no sale el mensaje.
#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Skip {
    /// Al final sí la atendieron, o alguien corrigió el resultado.
    Answered,
    /// Terminó hace demasiado, o antes de que existiera este mensaje.
    Late,
    /// La clínica lo tiene apagado.
    Off,
    /// La clínica no usa los mensajes, no tiene número o falta la aprobación de las operadoras.
    NoSender,
    /// Número oculto, o al que no se puede escribir.
    NoPhone,
    /// Pidió no recibir mensajes.
    OptedOut,
    /// Alguien de la clínica ya habló con la persona, le escribió o cerró su tarea.
    Attended,
    /// Ya le salió uno en las últimas 24 horas.
    Recent,
}

/// Lo que hay que saber de una llamada para decidir.
#[allow(clippy::struct_excessive_bools, reason = "son hechos independientes")]
#[derive(Clone, Debug)]
struct Facts {
    /// Nadie la atendió, ni según los eventos ni según una corrección.
    missed: bool,
    /// Cuánto hace que terminó, con la hora de verdad.
    age: TimeDelta,
    /// Terminó antes de que la clínica tuviera este mensaje encendido.
    before: bool,
    enabled: bool,
    can_send: bool,
    phone: Option<String>,
    no_texts: bool,
    attended: bool,
    recent: bool,
}

/// A qué teléfono se escribe, o por qué no.
fn decide(facts: &Facts) -> Result<&str, Skip> {
    if !facts.missed {
        return Err(Skip::Answered);
    }
    if facts.before || facts.age > MAX_AGE {
        return Err(Skip::Late);
    }
    if !facts.enabled {
        return Err(Skip::Off);
    }
    if !facts.can_send {
        return Err(Skip::NoSender);
    }
    let phone = facts
        .phone
        .as_deref()
        .filter(|phone| numbers::is_number(phone))
        .ok_or(Skip::NoPhone)?;
    if facts.no_texts {
        return Err(Skip::OptedOut);
    }
    if facts.attended {
        return Err(Skip::Attended);
    }
    if facts.recent {
        return Err(Skip::Recent);
    }
    Ok(phone)
}

/// El nombre de pila. Quien solo tiene el teléfono por nombre no tiene ninguno.
fn first_name(name: &str) -> Option<&str> {
    name.split_whitespace()
        .next()
        .filter(|word| word.chars().any(char::is_alphabetic) && word.chars().count() <= 40)
}

/// Parte del texto preparado de la web (`missedCallText`), en el idioma de la empresa. Lleva las dos
/// palabras para darse de baja porque el paciente puede hablar el otro idioma.
fn compose(english: bool, name: Option<&str>, clinic: &str) -> String {
    // Las clínicas nuevas tienen nombres de hasta 80 caracteres; las antiguas no tenían tope.
    let clinic: String = clinic.chars().take(120).collect();
    if english {
        let hello = name.map_or("Hi".to_owned(), |name| format!("Hi {name}"));
        format!(
            "{hello}, we received your call to {clinic}. What time is good for us to call you back? Reply STOP or ALTO to get no more messages."
        )
    } else {
        let hello = name.map_or("Hola".to_owned(), |name| format!("Hola, {name}"));
        format!(
            "{hello}. Recibimos su llamada a {clinic}. ¿A qué hora le viene bien que le llamemos? Responda ALTO o STOP para no recibir más mensajes."
        )
    }
}

/// Cada cuánto se mira si hay llamadas perdidas nuevas.
const PAUSE: Duration = Duration::from_secs(5);

#[derive(sqlx::FromRow)]
struct Row {
    missed: bool,
    ended_at: DateTime<Utc>,
    /// Segundos desde que terminó.
    age: f64,
    before: bool,
    enabled: bool,
    texting: bool,
    sms_number: Option<String>,
    sms_registration: SmsRegistration,
    organization_id: Uuid,
    location_id: Uuid,
    clinic: String,
    locale: String,
    contact_id: Option<Uuid>,
    phone: Option<String>,
}

/// Quién llamó, según su teléfono en esa clínica.
struct Caller {
    /// Las fichas con ese teléfono; la primera es la que lleva la conversación.
    contacts: Vec<Uuid>,
    /// Vacío si no se sabe, o si dos personas comparten el teléfono.
    name: Option<String>,
    no_texts: bool,
}

async fn load(tx: &mut PgConnection, call_id: Uuid, now: DateTime<Utc>) -> sqlx::Result<Row> {
    // Una llamada de la centralita se mide con la hora de verdad; una simulada, con la de la demo.
    sqlx::query_as(
        "SELECT k.outcome IN ('missed', 'busy', 'failed', 'voicemail')
                    AND k.original_outcome IN ('missed', 'busy', 'failed', 'voicemail') AS missed,
                k.ended_at, EXTRACT(epoch FROM a.age)::float8 AS age,
                now() - a.age < l.missed_call_text_since AS before,
                l.missed_call_text AS enabled,
                EXISTS (SELECT 1 FROM location_modules x
                        WHERE x.location_id = l.id AND x.module = 'texting') AS texting,
                l.sms_number, l.sms_registration, k.organization_id, k.location_id, l.name AS clinic,
                o.default_locale AS locale, k.contact_id,
                CASE WHEN v.call_id IS NULL THEN c.phone ELSE v.caller END AS phone
         FROM calls k
         JOIN locations l ON l.id = k.location_id
         JOIN organizations o ON o.id = k.organization_id
         LEFT JOIN voice_calls v ON v.call_id = k.id
         LEFT JOIN contacts c ON c.id = k.contact_id
         CROSS JOIN LATERAL (SELECT CASE WHEN v.call_id IS NULL THEN $2 - k.ended_at
                                         ELSE now() - (k.ended_at - v.shift) END AS age) a
         WHERE k.id = $1",
    )
    .bind(call_id)
    .bind(now)
    .fetch_one(tx)
    .await
}

async fn caller(tx: &mut PgConnection, row: &Row) -> sqlx::Result<Caller> {
    let found: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id, name, no_texts FROM contacts
         WHERE location_id = $1 AND (phone = $2 OR id = $3)
         ORDER BY id = $3 DESC NULLS LAST, id FOR UPDATE",
    )
    .bind(row.location_id)
    .bind(&row.phone)
    .bind(row.contact_id)
    .fetch_all(tx)
    .await?;
    Ok(Caller {
        name: match &found[..] {
            [(_, name, _)] => first_name(name).map(str::to_owned),
            _ => None,
        },
        no_texts: found.iter().any(|(.., no_texts)| *no_texts),
        contacts: found.into_iter().map(|(id, ..)| id).collect(),
    })
}

/// Si alguien de la clínica ya habló con la persona, le escribió o cerró su tarea desde que terminó la
/// llamada, y si ya le salió un mensaje automático en las últimas 24 horas.
async fn already(
    tx: &mut PgConnection,
    call_id: Uuid,
    row: &Row,
    caller: &Caller,
    now: DateTime<Utc>,
) -> sqlx::Result<(bool, bool)> {
    sqlx::query_as(
        "WITH theirs AS (
             SELECT k.id, k.outcome, k.ended_at
             FROM calls k LEFT JOIN voice_calls v ON v.call_id = k.id
             WHERE k.location_id = $1 AND (k.contact_id = ANY($2) OR v.caller = $3))
         SELECT EXISTS (SELECT 1 FROM messages m
                        WHERE m.contact_id = ANY($2) AND m.sent_by IS NOT NULL AND m.at >= $4)
             OR EXISTS (SELECT 1 FROM outbound_calls o
                        WHERE o.location_id = $1 AND (o.contact_id = ANY($2) OR o.phone = $3)
                          AND o.answered_at IS NOT NULL AND (o.ended_at IS NULL OR o.ended_at >= $4))
             OR EXISTS (SELECT 1 FROM theirs t
                        WHERE t.id <> $5
                          AND (t.outcome = 'answered' AND t.ended_at >= $4
                               -- Está hablando ahora mismo.
                               OR t.ended_at IS NULL AND EXISTS (
                                   SELECT 1 FROM call_events e
                                   WHERE e.call_id = t.id AND e.detail ->> 'kind' = 'answered')))
             -- Lo que alguien hizo a mano en la bandeja, en esta llamada o en otra de la misma persona.
             OR EXISTS (SELECT 1 FROM theirs t JOIN task_events e ON e.call_id = t.id
                        WHERE e.user_id IS NOT NULL AND e.at >= $4
                          AND (e.detail ->> 'action' IN ('book', 'dismiss')
                               OR e.detail ->> 'action' = 'attempt' AND e.detail ->> 'result' = 'contacted')),
                EXISTS (SELECT 1 FROM messages m
                        WHERE m.contact_id = ANY($2) AND m.automatic AND m.at > $6 - interval '24 hours')",
    )
    .bind(row.location_id)
    .bind(&caller.contacts)
    .bind(&row.phone)
    .bind(row.ended_at)
    .bind(call_id)
    .bind(now)
    .fetch_one(tx)
    .await
}

/// La ficha en la que queda la conversación. Quien llama sin tenerla queda apuntado con su teléfono por
/// nombre, como quien escribe sin tenerla, y sus llamadas pasan a ser suyas: así la siguiente se suma a
/// la misma tarea.
async fn contact(
    tx: &mut PgConnection,
    row: &Row,
    caller: &Caller,
    phone: &str,
) -> sqlx::Result<Uuid> {
    if let Some(known) = caller.contacts.first() {
        return Ok(*known);
    }
    let id = texting::add_contact(tx, row.organization_id, row.location_id, phone).await?;
    sqlx::query(
        "UPDATE calls k SET contact_id = $2 FROM voice_calls v
         WHERE v.call_id = k.id AND k.location_id = $1 AND k.contact_id IS NULL AND v.caller = $3",
    )
    .bind(row.location_id)
    .bind(id)
    .bind(phone)
    .execute(tx)
    .await?;
    Ok(id)
}

/// Decide una llamada y, si toca, deja guardado el mensaje. Todo se mira aquí, con la persona
/// bloqueada y justo antes de enviar. Vacío: ya estaba decidida, o no sale.
async fn settle(tx: &mut PgConnection, call_id: Uuid) -> anyhow::Result<Option<texting::Outgoing>> {
    // Las llamadas mandan: si algo de esta persona está ocupado, se deja para el repaso siguiente. El
    // plazo es menor que el que tarda la base de datos en deshacer un bloqueo cruzado, así que si hay
    // que ceder, cede el mensaje y nunca la llamada.
    sqlx::query("SET LOCAL lock_timeout = '500ms'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT 1 FROM calls WHERE id = $1 FOR UPDATE")
        .bind(call_id)
        .execute(&mut *tx)
        .await?;
    inbox::lock_person(tx, call_id).await?;
    let first = sqlx::query(
        "INSERT INTO missed_call_texts (call_id) SELECT id FROM calls WHERE id = $1
         ON CONFLICT (call_id) DO NOTHING",
    )
    .bind(call_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !first {
        return Ok(None);
    }
    let now = clock::now(tx).await?;
    let row = load(tx, call_id, now).await?;
    // Bloquea sus fichas: quien le esté escribiendo ahora mismo, o su «ALTO», termina antes.
    let caller = caller(tx, &row).await?;
    let (attended, recent) = already(tx, call_id, &row, &caller, now).await?;
    let sender = texting::sender(row.sms_number.as_deref(), row.sms_registration);
    let facts = Facts {
        missed: row.missed,
        age: TimeDelta::milliseconds((row.age * 1000.0) as i64),
        before: row.before,
        enabled: row.enabled,
        can_send: row.texting && sender.is_some(),
        phone: row.phone.clone(),
        no_texts: caller.no_texts,
        attended,
        recent,
    };
    match decide(&facts) {
        Ok(phone) => {
            let text = compose(row.locale == "en", caller.name.as_deref(), &row.clinic);
            let contact_id = contact(tx, &row, &caller, phone).await?;
            Ok(Some(
                texting::automatic(tx, contact_id, phone, &text).await?,
            ))
        }
        Err(why) => {
            sqlx::query("UPDATE missed_call_texts SET skipped = $2 WHERE call_id = $1")
                .bind(call_id)
                .bind(why)
                .execute(tx)
                .await?;
            Ok(None)
        }
    }
}

/// Otra parte de la aplicación tenía ocupada a esa persona.
fn is_busy(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref(), Some(sqlx::Error::Database(error))
        if matches!(error.code().as_deref(), Some("55P03" | "40P01")))
}

async fn attend(pool: &PgPool, carrier: &SmsCarrier, call_id: Uuid) -> anyhow::Result<bool> {
    let mut tx = pool.begin().await?;
    let outgoing = settle(&mut tx, call_id).await?;
    // Queda guardado antes de salir. Si se corta aquí, ese mensaje no sale: mejor ninguno que dos.
    tx.commit().await?;
    let Some(outgoing) = outgoing else {
        return Ok(false);
    };
    texting::deliver(pool, carrier, &outgoing).await?;
    Ok(true)
}

/// Un repaso: decide las llamadas perdidas que acaban de terminar. Devuelve cuántos mensajes salieron.
pub async fn send_due(pool: &PgPool, carrier: &SmsCarrier) -> sqlx::Result<usize> {
    let mut connection = pool.acquire().await?;
    let now = clock::now(&mut connection).await?;
    // Con margen sobre los quince minutos, para que conste por qué no salió.
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT k.id FROM calls k
         WHERE k.outcome IN ('missed', 'busy', 'failed', 'voicemail')
           AND k.ended_at > $1 - interval '1 hour'
           AND NOT EXISTS (SELECT 1 FROM missed_call_texts d WHERE d.call_id = k.id)
         ORDER BY k.ended_at, k.id",
    )
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    drop(connection);
    let mut sent = 0;
    for call_id in due {
        // El fallo de una no deja sin mensaje a las demás.
        match attend(pool, carrier, call_id).await {
            Ok(went) => sent += usize::from(went),
            Err(error) if is_busy(&error) => {}
            Err(error) => {
                tracing::error!(
                    ?error,
                    "no se pudo atender una llamada perdida con un mensaje"
                );
                monitoring::report("mensajes", &monitoring::name_of(&error));
            }
        }
    }
    Ok(sent)
}

/// Mientras el servidor esté en marcha.
pub async fn follow(pool: PgPool, carrier: SmsCarrier) {
    loop {
        if let Err(error) = send_due(&pool, &carrier).await {
            tracing::warn!(?error, "no se pudo mirar si hay llamadas perdidas nuevas");
            monitoring::report("mensajes", &monitoring::name_of_database(&error));
        }
        tokio::time::sleep(PAUSE).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texting::MAX_TEXT;

    fn missed() -> Facts {
        Facts {
            missed: true,
            age: TimeDelta::seconds(5),
            before: false,
            enabled: true,
            can_send: true,
            phone: Some("+17135550100".into()),
            no_texts: false,
            attended: false,
            recent: false,
        }
    }

    #[test]
    fn sale_si_nadie_la_atendio_y_nada_lo_impide() {
        assert_eq!(decide(&missed()), Ok("+17135550100"));
        let on_time = Facts {
            age: MAX_AGE,
            ..missed()
        };
        assert!(decide(&on_time).is_ok());
    }

    #[test]
    fn cada_motivo_por_si_solo_lo_impide() {
        type Change = fn(&mut Facts);
        let cases: [(Change, Skip); 10] = [
            (|f| f.missed = false, Skip::Answered),
            (|f| f.age = MAX_AGE + TimeDelta::seconds(1), Skip::Late),
            (|f| f.before = true, Skip::Late),
            (|f| f.enabled = false, Skip::Off),
            (|f| f.can_send = false, Skip::NoSender),
            (|f| f.phone = None, Skip::NoPhone),
            (|f| f.phone = Some("8001".into()), Skip::NoPhone),
            (|f| f.no_texts = true, Skip::OptedOut),
            (|f| f.attended = true, Skip::Attended),
            (|f| f.recent = true, Skip::Recent),
        ];
        for (change, why) in cases {
            let mut facts = missed();
            change(&mut facts);
            assert_eq!(decide(&facts), Err(why));
        }
    }

    #[test]
    fn el_texto_va_en_cada_idioma_con_la_clinica_y_como_darse_de_baja() {
        assert_eq!(
            compose(false, Some("Ana"), "Clínica Jacaranda"),
            "Hola, Ana. Recibimos su llamada a Clínica Jacaranda. ¿A qué hora le viene bien que le llamemos? Responda ALTO o STOP para no recibir más mensajes."
        );
        assert_eq!(
            compose(true, Some("Ana"), "Clínica Jacaranda"),
            "Hi Ana, we received your call to Clínica Jacaranda. What time is good for us to call you back? Reply STOP or ALTO to get no more messages."
        );
        assert!(
            compose(false, None, "Clínica Cedro")
                .starts_with("Hola. Recibimos su llamada a Clínica Cedro.")
        );
        assert!(
            compose(true, None, "Clínica Cedro")
                .starts_with("Hi, we received your call to Clínica Cedro.")
        );
    }

    #[test]
    fn solo_el_nombre_de_pila_y_nunca_un_telefono() {
        assert_eq!(first_name("Ana Ejemplo"), Some("Ana"));
        assert_eq!(first_name("  Íñigo "), Some("Íñigo"));
        for name in ["+17135550123", "713 555 0123", "", "   ", &"a".repeat(41)] {
            assert_eq!(first_name(name), None, "{name}");
        }
    }

    #[test]
    fn nunca_pasa_de_lo_que_cabe_en_un_mensaje() {
        let long = "ñ".repeat(600);
        for english in [false, true] {
            let text = compose(english, Some(&"a".repeat(40)), &long);
            assert!(text.chars().count() <= MAX_TEXT, "{}", text.chars().count());
            assert!(text.contains("STOP") && text.contains("ALTO"));
        }
    }
}
