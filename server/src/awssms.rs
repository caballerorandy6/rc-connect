//! Los mensajes de texto de verdad, por AWS End User Messaging.
//! Se envía con una llamada firmada; lo que escriben los pacientes y lo que fue de cada envío
//! llega a una cola (SQS) que se vacía de vez en cuando: así el servidor no tiene que estar abierto a internet.
//! Nada de lo que contesta AWS se escribe en el registro: puede llevar teléfonos y textos.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use aws_lc_rs::hmac;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::carriers::Delivery;

const METADATA: &str = "http://169.254.169.254";

/// Con qué se firma. Las del servidor caducan y se renuevan solas.
#[derive(Clone)]
pub struct Keys {
    pub id: String,
    pub secret: String,
    pub token: Option<String>,
    /// Sin fecha: no caducan.
    pub until: Option<DateTime<Utc>>,
}

pub struct AwsSms {
    region: String,
    /// La cola a la que llega lo que escriben los pacientes y lo que fue de cada envío.
    queue: String,
    /// El conjunto de configuración que manda a esa cola lo que fue de cada envío.
    configuration: Option<String>,
    sms_url: String,
    sqs_url: String,
    keys: Mutex<Option<Keys>>,
    agent: ureq::Agent,
}

impl std::fmt::Debug for AwsSms {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Sin las claves.
        f.debug_struct("AwsSms")
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

/// Algo que esperaba en la cola.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// Un paciente escribió a una clínica.
    Incoming {
        id: String,
        from: String,
        to: String,
        text: String,
    },
    /// Se sabe cómo acabó un envío.
    Outcome { message: String, delivery: Delivery },
    /// Nada que nos importe: un estado intermedio u otra cosa.
    Other,
}

/// Lo que se saca de la cola, con el resguardo para borrarlo.
#[derive(Debug)]
pub struct Queued {
    pub event: Event,
    receipt: String,
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn mac(key: &[u8], text: &str) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), text.as_bytes())
        .as_ref()
        .to_vec()
}

#[allow(
    clippy::too_many_arguments,
    reason = "son las piezas que firma el protocolo"
)]
/// La firma de una petición (Signature Version 4). `headers` va en minúsculas y ordenado, y entra entero en la firma.
fn authorization(
    keys: &Keys,
    region: &str,
    service: &str,
    at: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> String {
    let day = &at[..8];
    let signed = headers
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(";");
    let canonical = format!(
        "{method}\n{path}\n\n{}\n{signed}\n{}",
        headers
            .iter()
            .map(|(name, value)| format!("{name}:{value}\n"))
            .collect::<String>(),
        hex(&Sha256::digest(body)),
    );
    let scope = format!("{day}/{region}/{service}/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{at}\n{scope}\n{}",
        hex(&Sha256::digest(canonical.as_bytes()))
    );
    let mut key = mac(format!("AWS4{}", keys.secret).as_bytes(), day);
    for part in [region, service, "aws4_request"] {
        key = mac(&key, part);
    }
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={}",
        keys.id,
        hex(&mac(&key, &to_sign))
    )
}

/// Qué dice de un envío un aviso de AWS. Solo cuenta lo definitivo.
fn outcome(status: &str, is_final: bool) -> Option<Delivery> {
    match status {
        "DELIVERED" | "SUCCESSFUL" => Some(Delivery::Sent),
        // Aún puede llegar.
        "PENDING" | "QUEUED" | "ACCEPTED" | "SENT" => None,
        _ if is_final => Some(Delivery::Failed),
        _ => None,
    }
}

/// Lo que trae un mensaje de la cola. Llega envuelto por el servicio de avisos, o tal cual.
fn event(body: &str) -> Event {
    let Ok(outer) = serde_json::from_str::<Value>(body) else {
        return Event::Other;
    };
    let inner = match outer.get("Message").and_then(Value::as_str) {
        Some(message) => serde_json::from_str::<Value>(message).unwrap_or(Value::Null),
        None => outer,
    };
    let text = |name: &str| {
        inner
            .get(name)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    };
    if let (Some(id), Some(from), Some(to), Some(body)) = (
        text("inboundMessageId"),
        text("originationNumber"),
        text("destinationNumber"),
        text("messageBody"),
    ) {
        return Event::Incoming {
            id: id.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
            text: body.to_owned(),
        };
    }
    if let (Some(message), Some(status)) = (text("messageId"), text("messageStatus")) {
        let is_final = inner
            .get("isFinal")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(delivery) = outcome(status, is_final) {
            return Event::Outcome {
                message: message.to_owned(),
                delivery,
            };
        }
    }
    Event::Other
}

/// El nombre del error que da AWS, sin el mensaje: ese puede repetir lo enviado.
fn error_name(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("__type")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .map_or_else(
            || "desconocido".to_owned(),
            |name| {
                name.rsplit('#')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .take(60)
                    .collect()
            },
        )
}

impl AwsSms {
    /// `keys` fijas solo fuera de AWS; en el servidor se usan las de su rol.
    pub fn new(
        region: String,
        queue: String,
        configuration: Option<String>,
        keys: Option<Keys>,
    ) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            sms_url: format!("https://sms-voice.{region}.amazonaws.com/"),
            sqs_url: format!("https://sqs.{region}.amazonaws.com/"),
            region,
            queue,
            configuration,
            keys: Mutex::new(keys),
            agent,
        }
    }

    /// Para las pruebas: habla con otro servidor en vez de con AWS.
    #[must_use]
    pub fn at(mut self, url: &str) -> Self {
        self.sms_url = url.to_owned();
        self.sqs_url = url.to_owned();
        self
    }

    /// Las claves con las que firmar: las que hay si siguen valiendo, o las del rol del servidor.
    fn keys(&self) -> Result<Keys> {
        let mut held = self.keys.lock().map_err(|_| anyhow!("claves bloqueadas"))?;
        if let Some(keys) = held.as_ref()
            && keys
                .until
                .is_none_or(|until| until > Utc::now() + chrono::Duration::minutes(5))
        {
            return Ok(keys.clone());
        }
        let read =
            |response: Result<ureq::http::Response<ureq::Body>, ureq::Error>| -> Result<String> {
                let mut response =
                    response.map_err(|_| anyhow!("el servidor no pudo pedir sus claves de AWS"))?;
                if !response.status().is_success() {
                    bail!("el servidor no tiene claves de AWS");
                }
                Ok(response.body_mut().read_to_string()?)
            };
        let session = read(
            self.agent
                .put(format!("{METADATA}/latest/api/token"))
                .header("x-aws-ec2-metadata-token-ttl-seconds", "60")
                .send_empty(),
        )?;
        let base = format!("{METADATA}/latest/meta-data/iam/security-credentials/");
        let role = read(
            self.agent
                .get(&base)
                .header("x-aws-ec2-metadata-token", &session)
                .call(),
        )?;
        let role = role
            .lines()
            .next()
            .context("el servidor no tiene rol de AWS")?
            .trim();
        let answer = read(
            self.agent
                .get(format!("{base}{role}"))
                .header("x-aws-ec2-metadata-token", &session)
                .call(),
        )?;
        let answer: Value = serde_json::from_str(&answer).context("claves de AWS ilegibles")?;
        let text = |name: &str| answer.get(name).and_then(Value::as_str).map(str::to_owned);
        let keys = Keys {
            id: text("AccessKeyId").context("claves de AWS incompletas")?,
            secret: text("SecretAccessKey").context("claves de AWS incompletas")?,
            token: text("Token"),
            until: text("Expiration").and_then(|at| at.parse().ok()),
        };
        *held = Some(keys.clone());
        Ok(keys)
    }

    /// Una llamada firmada. Espera a la red, así que va en un hilo aparte.
    async fn call(
        self: &Arc<Self>,
        service: &'static str,
        target: &'static str,
        body: Value,
    ) -> Result<Value> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let keys = this.keys()?;
            let url = if service == "sqs" {
                &this.sqs_url
            } else {
                &this.sms_url
            };
            let host = url
                .split("://")
                .nth(1)
                .and_then(|rest| rest.split('/').next())
                .context("dirección de AWS no válida")?;
            let body = body.to_string();
            let at = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
            let kind = "application/x-amz-json-1.0";
            let mut headers = vec![
                ("content-type", kind),
                ("host", host),
                ("x-amz-date", at.as_str()),
            ];
            if let Some(token) = &keys.token {
                headers.push(("x-amz-security-token", token));
            }
            headers.push(("x-amz-target", target));
            let signature = authorization(
                &keys,
                &this.region,
                service,
                &at,
                "POST",
                "/",
                &headers,
                body.as_bytes(),
            );
            let mut request = this.agent.post(url).header("authorization", &signature);
            for (name, value) in headers.iter().filter(|(name, _)| *name != "host") {
                request = request.header(*name, *value);
            }
            let mut response = request
                .send(body.as_str())
                .map_err(|_| anyhow!("no se pudo hablar con AWS"))?;
            let status = response.status();
            let answer = response
                .body_mut()
                .read_to_string()
                .context("respuesta de AWS cortada")?;
            if !status.is_success() {
                bail!("AWS rechazó {target}: {}", error_name(&answer));
            }
            if answer.trim().is_empty() {
                return Ok(Value::Null);
            }
            serde_json::from_str(&answer).context("respuesta de AWS ilegible")
        })
        .await?
    }

    /// Entrega un mensaje para que salga desde el número de la clínica. Devuelve cómo lo llama AWS.
    pub async fn send(self: &Arc<Self>, from: &str, to: &str, text: &str) -> Result<String> {
        let mut body = json!({
            "DestinationPhoneNumber": to,
            "OriginationIdentity": from,
            "MessageBody": text,
            // No es publicidad: son conversaciones con pacientes.
            "MessageType": "TRANSACTIONAL",
        });
        if let Some(configuration) = &self.configuration {
            body["ConfigurationSetName"] = json!(configuration);
        }
        let answer = self
            .call("sms-voice", "PinpointSMSVoiceV2.SendTextMessage", body)
            .await?;
        answer
            .get("MessageId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .context("AWS aceptó el mensaje sin decir cómo lo llama")
    }

    /// Lo que espera en la cola, hasta diez cosas. Nadie más las verá durante un minuto.
    pub async fn waiting(self: &Arc<Self>) -> Result<Vec<Queued>> {
        let body =
            json!({ "QueueUrl": self.queue, "MaxNumberOfMessages": 10, "VisibilityTimeout": 60 });
        let answer = self.call("sqs", "AmazonSQS.ReceiveMessage", body).await?;
        let messages = answer
            .get("Messages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(messages
            .iter()
            .filter_map(|message| {
                Some(Queued {
                    event: event(message.get("Body")?.as_str()?),
                    receipt: message.get("ReceiptHandle")?.as_str()?.to_owned(),
                })
            })
            .collect())
    }

    /// Quita de la cola algo ya atendido.
    pub async fn done(self: &Arc<Self>, queued: &Queued) -> Result<()> {
        let body = json!({ "QueueUrl": self.queue, "ReceiptHandle": queued.receipt });
        self.call("sqs", "AmazonSQS.DeleteMessage", body)
            .await
            .map(|_| ())
    }

    /// Pregunta algo que no cuesta ni cambia nada: sirve para saber si la cuenta y la firma valen.
    pub async fn check(self: &Arc<Self>) -> Result<()> {
        self.call(
            "sms-voice",
            "PinpointSMSVoiceV2.DescribeAccountAttributes",
            json!({}),
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firma_como_el_ejemplo_que_publica_aws() {
        // El caso «post-vanilla» de la colección de pruebas de Signature Version 4.
        let keys = Keys {
            id: "AKIDEXAMPLE".into(),
            secret: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
            token: None,
            until: None,
        };
        let headers = [
            ("host", "example.amazonaws.com"),
            ("x-amz-date", "20150830T123600Z"),
        ];
        assert_eq!(
            authorization(
                &keys,
                "us-east-1",
                "service",
                "20150830T123600Z",
                "POST",
                "/",
                &headers,
                b""
            ),
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
             SignedHeaders=host;x-amz-date, \
             Signature=5da7c1a2acd57cee7505fc6676e4e544621c30862966e37dddb68e92efbe5d6b"
        );
    }

    #[test]
    fn entiende_lo_que_escribe_un_paciente_venga_envuelto_o_no() {
        let inner = r#"{"originationNumber":"+17135550142","destinationNumber":"+18325550101","messageKeyword":"X","messageBody":"Hola","inboundMessageId":"abc-1"}"#;
        let expected = Event::Incoming {
            id: "abc-1".into(),
            from: "+17135550142".into(),
            to: "+18325550101".into(),
            text: "Hola".into(),
        };
        assert_eq!(event(inner), expected);
        let wrapped = json!({ "Type": "Notification", "Message": inner }).to_string();
        assert_eq!(event(&wrapped), expected);
        for other in [
            "",
            "no es json",
            "{}",
            r#"{"Message":"tampoco"}"#,
            r#"{"originationNumber":"+1"}"#,
        ] {
            assert_eq!(event(other), Event::Other, "{other}");
        }
    }

    #[test]
    fn de_un_envio_solo_cuenta_lo_definitivo() {
        let notice = |status: &str, is_final: bool| {
            event(&json!({ "eventType": "TEXT_X", "messageId": "m-1", "messageStatus": status, "isFinal": is_final }).to_string())
        };
        let ended = |delivery| Event::Outcome {
            message: "m-1".into(),
            delivery,
        };
        assert_eq!(notice("DELIVERED", true), ended(Delivery::Sent));
        assert_eq!(notice("SUCCESSFUL", false), ended(Delivery::Sent));
        for failed in [
            "INVALID",
            "BLOCKED",
            "CARRIER_BLOCKED",
            "UNREACHABLE",
            "SPAM",
            "TTL_EXPIRED",
            "UNKNOWN",
            "FAILED",
        ] {
            assert_eq!(notice(failed, true), ended(Delivery::Failed), "{failed}");
            assert_eq!(notice(failed, false), Event::Other, "{failed}");
        }
        for waiting in ["PENDING", "QUEUED", "ACCEPTED", "SENT"] {
            assert_eq!(notice(waiting, true), Event::Other, "{waiting}");
        }
    }

    #[test]
    fn de_un_error_solo_cuenta_el_nombre() {
        let body = r#"{"__type":"com.amazonaws.pinpointsmsvoicev2#ValidationException","Message":"+17135550142 no vale"}"#;
        assert_eq!(error_name(body), "ValidationException");
        assert_eq!(error_name("<html>"), "desconocido");
    }

    /// Habla con AWS de verdad con claves inventadas: comprueba el cifrado, la dirección y el formato.
    #[tokio::test]
    #[ignore = "sale a internet"]
    async fn aws_de_verdad_rechaza_unas_claves_inventadas() {
        let keys = Keys {
            id: "AKIAINVENTADA0000000".into(),
            secret: "inventada".into(),
            token: None,
            until: None,
        };
        let sms = Arc::new(AwsSms::new(
            "us-east-2".into(),
            "https://sqs.us-east-2.amazonaws.com/0/x".into(),
            None,
            Some(keys),
        ));
        let error = format!("{:#}", sms.check().await.unwrap_err());
        assert!(
            error.contains("UnrecognizedClient") || error.contains("InvalidSignature"),
            "{error}"
        );
        let error = format!("{:#}", sms.waiting().await.unwrap_err());
        assert!(
            error.contains("InvalidClientTokenId") || error.contains("UnrecognizedClient"),
            "{error}"
        );
    }

    /// Con las claves del entorno, pregunta a AWS algo que ni cuesta ni cambia nada: comprueba la firma entera.
    #[tokio::test]
    #[ignore = "sale a internet y necesita claves"]
    async fn aws_de_verdad_acepta_la_firma() {
        let keys = Keys {
            id: std::env::var("AWS_ACCESS_KEY_ID").unwrap(),
            secret: std::env::var("AWS_SECRET_ACCESS_KEY").unwrap(),
            token: std::env::var("AWS_SESSION_TOKEN").ok(),
            until: None,
        };
        let sms = Arc::new(AwsSms::new(
            "us-east-2".into(),
            String::new(),
            None,
            Some(keys),
        ));
        // «Sin permiso» también vale: AWS solo lo dice después de dar la firma por buena.
        if let Err(error) = sms.check().await {
            assert!(format!("{error:#}").contains("AccessDenied"), "{error:#}");
        }
    }
}
