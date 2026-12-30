//! Mensajes de texto: quién los ve, qué cuenta como leído y quien pide no recibirlos.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn ana(pool: &PgPool) -> String {
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM contacts WHERE phone = '+17135550100'")
        .fetch_one(pool)
        .await
        .unwrap();
    format!("/api/contacts/{id}/messages")
}

async fn reply(app: &Router, text: &str) {
    let (status, _) = post(app, "", "/api/demo/texts", json!({ "body": text })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

async fn unread(app: &Router, cookie: &str) -> Value {
    get(app, cookie, "/api/tasks").await.1["unread"].clone()
}

#[sqlx::test]
async fn la_conversacion_va_y_viene_y_se_marca_como_leida(pool: PgPool) {
    let app = demo(&pool).await;
    let path = ana(&pool).await;
    let lucia = login(&app, "lucia").await;
    assert_eq!(get(&app, &lucia, "/api/conversations").await.1, json!([]));
    let (status, _) = post(
        &app,
        &lucia,
        &path,
        json!({ "body": " ¿Le llamamos hoy? " }),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(unread(&app, &lucia).await, 0);

    let (_, phone) = get(&app, "", "/api/demo/texts").await;
    assert_eq!(phone[0]["body"], "¿Le llamamos hoy?");
    reply(&app, "Sí, a las cinco").await;
    assert_eq!(unread(&app, &lucia).await, 1);
    let (_, list) = get(&app, &lucia, "/api/conversations").await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(
        (
            &list[0]["last_text"],
            &list[0]["last_incoming"],
            &list[0]["unread"]
        ),
        (&json!("Sí, a las cinco"), &json!(true), &json!(1))
    );

    let (_, thread) = post(&app, &lucia, &format!("{path}/open"), json!({})).await;
    let people: Vec<_> = thread["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| &message["person"])
        .collect();
    assert_eq!(people, [&json!("Lucía Ferrer"), &json!(null)]);
    assert_eq!(unread(&app, &lucia).await, 0);
}

#[sqlx::test]
async fn solo_ve_y_escribe_quien_atiende_esa_clinica(pool: PgPool) {
    let app = demo(&pool).await;
    let path = ana(&pool).await;
    reply(&app, "Hola").await;
    for (name, expected) in [
        ("elena", StatusCode::NO_CONTENT),
        ("marcos", StatusCode::NO_CONTENT),
        ("tomas", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::NOT_FOUND),
        ("jordan", StatusCode::NOT_FOUND),
        ("alex", StatusCode::NOT_FOUND),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(
            post(&app, &cookie, &path, json!({ "body": "Hola" }))
                .await
                .0,
            expected,
            "{name}"
        );
        let open = post(&app, &cookie, &format!("{path}/open"), json!({}))
            .await
            .0;
        assert_eq!(
            open == StatusCode::OK,
            expected == StatusCode::NO_CONTENT,
            "{name}"
        );
        let (_, list) = get(&app, &cookie, "/api/conversations").await;
        let seen = list.as_array().is_some_and(|list| !list.is_empty());
        assert_eq!(seen, expected == StatusCode::NO_CONTENT, "{name}");
    }
    assert_eq!(
        post(&app, "", &path, json!({ "body": "Hola" })).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn quien_pide_no_recibir_mensajes_no_recibe_mas(pool: PgPool) {
    let app = demo(&pool).await;
    let path = ana(&pool).await;
    let cookie = login(&app, "lucia").await;
    let write = async |text: &str| post(&app, &cookie, &path, json!({ "body": text })).await.0;
    assert_eq!(write("Hola").await, StatusCode::NO_CONTENT);
    reply(&app, "ALTO").await;
    assert_eq!(write("¿Seguro?").await, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, thread) = post(&app, &cookie, &format!("{path}/open"), json!({})).await;
    assert_eq!(thread["no_texts"], true);
    assert_eq!(thread["messages"].as_array().unwrap().len(), 2);
    reply(&app, "Alta").await;
    assert_eq!(write("Gracias").await, StatusCode::NO_CONTENT);

    for text in ["", "   ", &"a".repeat(481)] {
        assert_eq!(write(text).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(write(&"ñ".repeat(480)).await, StatusCode::NO_CONTENT);
}

async fn thread_of(pool: &PgPool, phone: &str) -> String {
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM contacts WHERE phone = $1")
        .bind(phone)
        .fetch_one(pool)
        .await
        .unwrap();
    format!("/api/contacts/{id}/messages")
}

async fn arrive(pool: &PgPool, dialed: &str, from: &str, text: &str) -> bool {
    let mut tx = pool.begin().await.unwrap();
    let taken = rc_connect::texting::receive(&mut tx, dialed, from, text, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    taken
}

#[sqlx::test]
async fn sin_la_aprobacion_de_las_operadoras_la_clinica_recibe_pero_no_envia(pool: PgPool) {
    let app = demo(&pool).await;
    let marcos = login(&app, "marcos").await;
    let (_, clinics) = get(&app, &marcos, "/api/clinics").await;
    let registered: Vec<_> = clinics
        .as_array()
        .unwrap()
        .iter()
        .map(|clinic| {
            (
                clinic["location"].as_str().unwrap(),
                clinic["sms_number"].as_str().unwrap(),
                clinic["sms_registration"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        registered,
        [
            ("Clínica Jacaranda", "+12815550101", "approved"),
            ("Clínica Magnolia", "+12815550102", "pending")
        ]
    );
    let phone: String = sqlx::query_scalar(
        "SELECT c.phone FROM contacts c JOIN locations l ON l.id = c.location_id
         WHERE l.name = 'Clínica Magnolia' ORDER BY c.id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let path = thread_of(&pool, &phone).await;
    let hello = json!({ "body": "Hola" });
    assert_eq!(
        post(&app, &marcos, &path, hello.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert!(arrive(&pool, "+12815550102", &phone, "¿Tienen cita mañana?").await);
    let (_, thread) = post(&app, &marcos, &format!("{path}/open"), json!({})).await;
    assert_eq!(thread["can_send"], false);
    assert_eq!(thread["messages"].as_array().unwrap().len(), 1);
    assert_eq!(thread["messages"][0]["status"], "received");

    let (_, thread) = post(
        &app,
        &marcos,
        &format!("{}/open", ana(&pool).await),
        json!({}),
    )
    .await;
    assert_eq!(thread["can_send"], true);
}

#[sqlx::test]
async fn lo_que_no_llega_queda_marcado_y_quien_escribe_sin_ficha_queda_apuntado(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let hello = json!({ "body": "Hola" });
    let mut statuses = Vec::new();
    // El segundo teléfono es un fijo en la demo.
    for phone in ["+17135550100", "+17135550101"] {
        let path = thread_of(&pool, phone).await;
        assert_eq!(
            post(&app, &lucia, &path, hello.clone()).await.0,
            StatusCode::NO_CONTENT
        );
        let (_, thread) = post(&app, &lucia, &format!("{path}/open"), json!({})).await;
        statuses.push(thread["messages"][0]["status"].clone());
    }
    assert_eq!(statuses, [json!("delivered"), json!("failed")]);

    assert!(arrive(&pool, "+12815550101", "+17135559999", "Quiero una cita").await);
    assert!(arrive(&pool, "+12815550101", "+17135559999", "Soy Rosa").await);
    assert!(!arrive(&pool, "+19995550000", "+17135559999", "Hola").await);
    let (_, list) = get(&app, &lucia, "/api/conversations").await;
    let new = &list[0];
    assert_eq!(
        (
            &new["contact"],
            &new["phone"],
            &new["unread"],
            &new["last_text"]
        ),
        (
            &json!("+17135559999"),
            &json!("+17135559999"),
            &json!(2),
            &json!("Soy Rosa")
        )
    );
    // Una sola ficha para ese número, y solo en la clínica a la que escribió.
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM contacts WHERE phone = '+17135559999'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
}
