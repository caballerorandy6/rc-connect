//! Lo que sale hacia Sentry: el fallo sí, los datos de las personas nunca.

mod common;

use std::{path::Path, sync::Arc};

use axum::http::StatusCode;
use common::{demo, get, login};
use rc_connect::{monitoring, routes};
use sentry::{
    Client, Hub, SentryFutureExt,
    protocol::{Breadcrumb, Event, Exception, Frame, LogEntry, Request, Stacktrace, User},
    test::TestTransport,
};
use sqlx::PgPool;

const SECRETS: [&str; 6] = [
    "Ana Ejemplo",
    "+17135550100",
    "ana@demo.example",
    "203.0.113.7",
    "sesion-secreta",
    "dolor de espalda",
];

/// Un envío igual al de verdad, pero que se queda aquí.
fn outbox() -> (Arc<Hub>, Arc<TestTransport>) {
    let transport = TestTransport::new();
    let options = monitoring::options()
        .dsn("https://clave@sentry.invalid/1")
        .transport(transport.clone());
    let client = Client::from_config(sentry::apply_defaults(options));
    let hub = Hub::new(Some(Arc::new(client)), Arc::default());
    (Arc::new(hub), transport)
}

/// Todo lo que saldría por la red, tal cual.
fn sent(transport: &TestTransport) -> Vec<String> {
    transport
        .fetch_and_clear_envelopes()
        .iter()
        .map(|envelope| {
            let mut bytes = Vec::new();
            envelope.to_writer(&mut bytes).unwrap();
            String::from_utf8(bytes).unwrap()
        })
        .collect()
}

#[test]
fn ningun_dato_personal_sale_aunque_venga_en_todos_los_campos() {
    let (hub, transport) = outbox();
    let secret = SECRETS.join(" ");
    let event = Event {
        message: Some(secret.clone()),
        logentry: Some(LogEntry {
            message: secret.clone(),
            params: vec![secret.clone().into()],
        }),
        culprit: Some(secret.clone()),
        server_name: Some(secret.clone().into()),
        user: Some(User {
            email: Some(secret.clone()),
            username: Some(secret.clone()),
            ..User::default()
        }),
        request: Some(Request {
            data: Some(secret.clone()),
            query_string: Some(secret.clone()),
            cookies: Some(secret.clone()),
            headers: [("cookie".into(), secret.clone())].into(),
            env: [("REMOTE_ADDR".into(), secret.clone())].into(),
            ..Request::default()
        }),
        breadcrumbs: vec![Breadcrumb {
            message: Some(secret.clone()),
            ..Breadcrumb::default()
        }]
        .into(),
        tags: [("paciente".into(), secret.clone())].into(),
        extra: [("nota".into(), secret.clone().into())].into(),
        exception: vec![Exception {
            ty: "Fallo".into(),
            value: Some(secret.clone()),
            stacktrace: Some(Stacktrace {
                frames: vec![Frame {
                    function: Some("guardar_cita".into()),
                    lineno: Some(42),
                    context_line: Some(secret.clone()),
                    vars: [("paciente".into(), secret.clone().into())].into(),
                    ..Frame::default()
                }],
                ..Stacktrace::default()
            }),
            ..Exception::default()
        }]
        .into(),
        ..Event::default()
    };
    hub.capture_event(event);

    let sent = sent(&transport);
    assert_eq!(sent.len(), 1);
    for secret in SECRETS {
        assert!(!sent[0].contains(secret), "se escapó {secret}: {}", sent[0]);
    }
    for useful in ["Fallo", "guardar_cita", "42", "rc-connect@"] {
        assert!(sent[0].contains(useful), "falta {useful}: {}", sent[0]);
    }
}

#[test]
fn si_el_programa_se_rompe_avisa_de_donde_sin_repetir_el_mensaje() {
    let (hub, transport) = outbox();
    Hub::run(hub, || {
        let _ = std::panic::catch_unwind(|| panic!("no existe Ana Ejemplo"));
    });
    let sent = sent(&transport);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("monitoring"), "{}", sent[0]);
    assert!(!sent[0].contains("Ana Ejemplo"), "{}", sent[0]);
}

#[sqlx::test]
async fn un_fallo_del_servidor_avisa_una_vez_y_con_la_ruta_sin_identificadores(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let (hub, transport) = outbox();
    pool.close().await;
    let id = "0000ca11-0000-0000-0000-000000000001";
    for _ in 0..3 {
        let (status, body) = get(&app, &cookie, &format!("/api/tasks/{id}"))
            .bind_hub(hub.clone())
            .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["error"], "error interno");
    }
    let sent = sent(&transport);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("GET /api/tasks/{id}"), "{}", sent[0]);
    assert!(sent[0].contains("BaseDeDatos cerrada"), "{}", sent[0]);
    assert!(!sent[0].contains(id), "{}", sent[0]);
}

#[sqlx::test]
async fn lo_que_no_es_un_fallo_no_avisa(pool: PgPool) {
    let app = demo(&pool).await;
    let (hub, transport) = outbox();
    for path in ["/api/tasks", "/api/no-existe"] {
        get(&app, "", path).bind_hub(hub.clone()).await;
    }
    assert!(sent(&transport).is_empty());
}

#[sqlx::test]
async fn un_dato_repetido_se_cuenta_por_la_regla_y_no_por_el_valor(pool: PgPool) {
    let _ = demo(&pool).await;
    let error = sqlx::query(
        "INSERT INTO users (id, name, email, password_hash)
         SELECT gen_random_uuid(), name, email, password_hash FROM users",
    )
    .execute(&pool)
    .await
    .unwrap_err();
    let name = monitoring::name_of_database(&error);
    assert!(name.starts_with("BaseDeDatos 23505 users_email"), "{name}");
    assert!(!name.contains('@'), "{name}");
    assert_eq!(monitoring::name_of(&error.into()), name);
}

#[sqlx::test]
async fn la_web_solo_recibe_direccion_si_esta_configurada(pool: PgPool) {
    let (_, off) = get(&demo(&pool).await, "", "/api/monitoring").await;
    assert_eq!(off["dsn"], serde_json::Value::Null);

    let dsn = "https://publica@o1.ingest.sentry.io/2";
    let app = routes::app(
        pool,
        false,
        None,
        Some(dsn.parse().unwrap()),
        Path::new("no-existe"),
    );
    let (_, on) = get(&app, "", "/api/monitoring").await;
    assert_eq!(on["dsn"], dsn);
    assert_eq!(on["environment"], "production");
}
