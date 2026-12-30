//! Mensajes de texto con un proveedor de verdad: aquí lo hace un servidor de mentira que contesta como AWS.

mod common;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing,
};
use common::{login, post};
use rc_connect::{
    awssms::{AwsSms, Keys},
    call_log::{CallRef, record},
    calls::{Event, EventKind},
    carriers::{FaxCarrier, SmsCarrier},
    missed, routes, seed, texting,
};
use serde_json::{Value, json};
use sqlx::PgPool;

const PATIENT: &str = "+17135550100";

/// Lo que el AWS de mentira ha visto y lo que tiene en la cola.
#[derive(Default)]
struct Provider {
    /// Qué se pidió y con qué.
    asked: Vec<(String, Value)>,
    /// Si alguna petición llegó sin firmar.
    unsigned: bool,
    queue: Vec<(String, String)>,
    /// Si es verdadero, hace como que no se entera de los borrados.
    forgets: bool,
}

type Shared = Arc<Mutex<Provider>>;

async fn answer(
    State(provider): State<Shared>,
    headers: HeaderMap,
    body: String,
) -> (StatusCode, String) {
    let mut provider = provider.lock().unwrap();
    let target = headers["x-amz-target"].to_str().unwrap().to_owned();
    let signed = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.starts_with("AWS4-HMAC-SHA256 Credential=AKIDPRUEBA/")
                && value.contains("x-amz-target")
        });
    provider.unsigned |= !signed || headers["content-type"] != "application/x-amz-json-1.0";
    let body: Value = serde_json::from_str(&body).unwrap();
    provider.asked.push((target.clone(), body.clone()));
    let reply = match target.as_str() {
        "PinpointSMSVoiceV2.SendTextMessage" if body["MessageBody"] == "Rechazado" => {
            let error = json!({ "__type": "com.amazonaws.pinpointsmsvoicev2#ValidationException" });
            return (StatusCode::BAD_REQUEST, error.to_string());
        }
        "PinpointSMSVoiceV2.SendTextMessage" => json!({ "MessageId": "m-77" }),
        "AmazonSQS.ReceiveMessage" => {
            let messages: Vec<_> = provider
                .queue
                .iter()
                .map(|(receipt, body)| json!({ "ReceiptHandle": receipt, "Body": body }))
                .collect();
            json!({ "Messages": messages })
        }
        "AmazonSQS.DeleteMessage" => {
            if !provider.forgets {
                let receipt = body["ReceiptHandle"].as_str().unwrap().to_owned();
                provider.queue.retain(|(waiting, _)| *waiting != receipt);
            }
            return (StatusCode::OK, String::new());
        }
        _ => return (StatusCode::BAD_REQUEST, "{}".to_owned()),
    };
    (StatusCode::OK, reply.to_string())
}

fn keys() -> Keys {
    Keys {
        id: "AKIDPRUEBA".into(),
        secret: "secreta".into(),
        token: None,
        until: None,
    }
}

/// Lo necesario para probar: la aplicación, el AWS de mentira, la conexión, la conversación de Ana y el número de su clínica.
struct Scene {
    app: Router,
    provider: Shared,
    aws: Arc<AwsSms>,
    path: String,
    clinic: String,
    lucia: String,
}

impl Scene {
    /// Una red de clínicas de verdad, con el AWS de mentira detrás si se pide.
    async fn new(pool: &PgPool, with_provider: bool, is_demo: bool) -> Self {
        seed::ensure_seeded(pool).await.unwrap();
        sqlx::query("UPDATE organizations SET is_demo = $1")
            .bind(is_demo)
            .execute(pool)
            .await
            .unwrap();
        let provider = Shared::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let fake = Router::new()
            .route("/", routing::post(answer))
            .with_state(provider.clone());
        tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
        let aws = AwsSms::new(
            "us-east-2".into(),
            "https://cola.example/1/sms".into(),
            Some("avisos".into()),
            Some(keys()),
        );
        let aws = Arc::new(aws.at(&url));
        let carrier = if with_provider {
            SmsCarrier::Aws(aws.clone())
        } else {
            SmsCarrier::Demo
        };
        let app = routes::app_with(
            pool.clone(),
            true,
            None,
            None,
            Path::new("no-existe"),
            FaxCarrier::Demo,
            carrier,
        );
        let (id, clinic): (uuid::Uuid, String) = sqlx::query_as(
            "SELECT c.id, l.sms_number FROM contacts c JOIN locations l ON l.id = c.location_id
             WHERE c.phone = $1",
        )
        .bind(PATIENT)
        .fetch_one(pool)
        .await
        .unwrap();
        let lucia = login(&app, "lucia").await;
        Self {
            app,
            provider,
            aws,
            path: format!("/api/contacts/{id}/messages"),
            clinic,
            lucia,
        }
    }

    async fn write(&self, text: &str) {
        let (status, _) = post(&self.app, &self.lucia, &self.path, json!({ "body": text })).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    /// El último mensaje de la conversación.
    async fn last(&self) -> Value {
        let path = format!("{}/open", self.path);
        let (_, thread) = post(&self.app, &self.lucia, &path, json!({})).await;
        thread["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    }

    fn queue(&self, bodies: &[String]) {
        self.provider.lock().unwrap().queue = bodies
            .iter()
            .enumerate()
            .map(|(index, body)| (format!("r{index}"), body.clone()))
            .collect();
    }
}

fn notice(status: &str, is_final: bool) -> String {
    let inner = json!({ "eventType": "TEXT_X", "messageId": "m-77", "messageStatus": status, "isFinal": is_final });
    json!({ "Type": "Notification", "Message": inner.to_string() }).to_string()
}

#[sqlx::test]
async fn un_mensaje_sale_firmado_y_se_cierra_cuando_aws_dice_si_llego(pool: PgPool) {
    let scene = Scene::new(&pool, true, false).await;
    scene.write("Le esperamos el lunes").await;
    assert_eq!(scene.last().await["status"], "sending");
    {
        let provider = scene.provider.lock().unwrap();
        assert!(!provider.unsigned);
        assert_eq!(provider.asked[0].0, "PinpointSMSVoiceV2.SendTextMessage");
        assert_eq!(
            provider.asked[0].1,
            json!({
                "DestinationPhoneNumber": PATIENT,
                "OriginationIdentity": scene.clinic,
                "MessageBody": "Le esperamos el lunes",
                "MessageType": "TRANSACTIONAL",
                "ConfigurationSetName": "avisos",
            })
        );
    }
    // Un estado intermedio no cambia nada; el definitivo, sí.
    scene.queue(&[notice("PENDING", false), notice("DELIVERED", true)]);
    assert_eq!(texting::sync(&pool, &scene.aws).await.unwrap(), 2);
    assert_eq!(scene.last().await["status"], "delivered");
    assert!(
        scene.provider.lock().unwrap().queue.is_empty(),
        "la cola queda vacía"
    );
    // Un fallo que llega tarde no deshace una entrega.
    scene.queue(&[notice("UNKNOWN", true)]);
    texting::sync(&pool, &scene.aws).await.unwrap();
    assert_eq!(scene.last().await["status"], "delivered");
}

#[sqlx::test]
async fn un_mensaje_que_aws_no_entrega_queda_como_fallido(pool: PgPool) {
    let scene = Scene::new(&pool, true, false).await;
    scene.write("Hola").await;
    scene.queue(&[notice("CARRIER_BLOCKED", true)]);
    texting::sync(&pool, &scene.aws).await.unwrap();
    assert_eq!(scene.last().await["status"], "failed");
}

#[sqlx::test]
async fn lo_que_escribe_un_paciente_se_guarda_una_sola_vez(pool: PgPool) {
    let scene = Scene::new(&pool, true, false).await;
    let incoming = |id: &str, to: &str, text: &str| {
        json!({ "originationNumber": PATIENT, "destinationNumber": to, "messageBody": text, "inboundMessageId": id })
            .to_string()
    };
    scene.queue(&[
        incoming("in-1", &scene.clinic, "¿A qué hora abren?"),
        incoming("in-2", "+12815550000", "Para otro sitio"),
        "esto no es nada".to_owned(),
    ]);
    // Como si el borrado de la cola se perdiera por el camino.
    scene.provider.lock().unwrap().forgets = true;
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let before = count().await;
    texting::sync(&pool, &scene.aws).await.unwrap();
    assert_eq!(
        count().await - before,
        1,
        "ni repetido ni el de otro número"
    );
    let message = scene.last().await;
    assert_eq!(
        (&message["body"], &message["status"]),
        (&json!("¿A qué hora abren?"), &json!("received"))
    );
}

#[sqlx::test]
async fn lo_de_la_demo_no_llega_nunca_a_aws(pool: PgPool) {
    let scene = Scene::new(&pool, true, true).await;
    scene.write("Hola").await;
    assert_eq!(scene.last().await["status"], "delivered");
    assert!(scene.provider.lock().unwrap().asked.is_empty());
}

#[sqlx::test]
async fn sin_proveedor_un_mensaje_de_una_clinica_de_verdad_no_se_da_por_enviado(pool: PgPool) {
    let scene = Scene::new(&pool, false, false).await;
    scene.write("Hola").await;
    assert_eq!(scene.last().await["status"], "failed");
    assert!(scene.provider.lock().unwrap().asked.is_empty());
}

#[sqlx::test]
async fn si_aws_rechaza_un_mensaje_queda_como_fallido(pool: PgPool) {
    let scene = Scene::new(&pool, true, false).await;
    scene.write("Rechazado").await;
    assert_eq!(scene.last().await["status"], "failed");
}

/// Ana llama con la clínica cerrada, y pasa el repaso que le escribe.
async fn miss_a_call(pool: &PgPool, aws: &Arc<AwsSms>) -> usize {
    let (contact_id, location_id, organization_id) =
        sqlx::query_as("SELECT id, location_id, organization_id FROM contacts WHERE phone = $1")
            .bind(PATIENT)
            .fetch_one(pool)
            .await
            .unwrap();
    let call = CallRef {
        id: uuid::Uuid::from_u128(7),
        organization_id,
        location_id,
        contact_id: Some(contact_id),
    };
    let mut tx = pool.begin().await.unwrap();
    for (sequence, kind) in (0..).zip([EventKind::Started, EventKind::Closed, EventKind::Ended]) {
        let event = Event {
            key: format!("paso-{sequence}"),
            sequence,
            at: chrono::Utc::now(),
            kind,
        };
        record(&mut tx, &call, &event).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO voice_calls (call_id, voice_id, dialed, shift, caller) VALUES ($1, '7', '8001', '0', $2)",
    )
    .bind(call.id)
    .bind(PATIENT)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    missed::send_due(pool, &SmsCarrier::Aws(aws.clone()))
        .await
        .unwrap()
}

#[sqlx::test]
async fn el_automatico_sale_por_el_proveedor_y_se_entera_de_si_llego(pool: PgPool) {
    let scene = Scene::new(&pool, true, false).await;
    assert_eq!(miss_a_call(&pool, &scene.aws).await, 1);
    let message = scene.last().await;
    assert_eq!(
        (&message["automatic"], &message["status"]),
        (&json!(true), &json!("sending"))
    );
    {
        let provider = scene.provider.lock().unwrap();
        assert_eq!(provider.asked.len(), 1);
        let sent = &provider.asked[0].1;
        assert_eq!(sent["DestinationPhoneNumber"], PATIENT);
        assert_eq!(sent["OriginationIdentity"], scene.clinic);
        assert_eq!(sent["MessageBody"], message["body"]);
    }
    scene.queue(&[notice("DELIVERED", true)]);
    texting::sync(&pool, &scene.aws).await.unwrap();
    assert_eq!(scene.last().await["status"], "delivered");
}

#[sqlx::test]
async fn si_el_proveedor_falla_la_llamada_sigue_por_devolver(pool: PgPool) {
    let scene = Scene::new(&pool, true, false).await;
    let broken = Arc::new(
        AwsSms::new(
            "us-east-2".into(),
            "https://cola.example/1/sms".into(),
            None,
            Some(keys()),
        )
        .at("http://127.0.0.1:1/"),
    );
    miss_a_call(&pool, &broken).await;
    assert_eq!(scene.last().await["status"], "failed");
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE status = 'open'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(open, 1);
}

#[sqlx::test]
async fn el_automatico_de_la_demo_no_llega_nunca_a_aws(pool: PgPool) {
    let scene = Scene::new(&pool, true, true).await;
    sqlx::query("DELETE FROM demo_clock")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(miss_a_call(&pool, &scene.aws).await, 1);
    assert_eq!(scene.last().await["status"], "delivered");
    assert!(scene.provider.lock().unwrap().asked.is_empty());
}
