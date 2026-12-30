//! Lo que cada clínica enciende o apaga: quién lo cambia y qué deja de verse.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, send};
use serde_json::{Value, json};
use sqlx::PgPool;

/// La clínica de Lucía y del paciente de la demo.
async fn jacaranda(app: &Router, cookie: &str) -> Value {
    let (status, list) = get(app, cookie, "/api/clinics").await;
    assert_eq!(status, StatusCode::OK);
    let found = list.as_array().unwrap().iter();
    found
        .clone()
        .find(|clinic| clinic["location"] == "Clínica Jacaranda")
        .unwrap()
        .clone()
}

/// Guarda los mismos ajustes cambiando solo las partes encendidas.
async fn switch(app: &Router, cookie: &str, clinic: &Value, modules: Value) -> StatusCode {
    let path = format!("/api/clinics/{}", clinic["id"].as_str().unwrap());
    let body = json!({
        "days": clinic["days"], "closed_days": clinic["closed_days"],
        "menu": clinic["menu"], "record": clinic["record"], "modules": modules,
        "fax_email": clinic["fax_email"], "voicemail_email": clinic["voicemail_email"], "report_email": clinic["report_email"],
    });
    send(app, cookie, "PUT", &path, Some(body)).await.0
}

async fn ana(pool: &PgPool) -> String {
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM contacts WHERE phone = '+17135550100'")
        .fetch_one(pool)
        .await
        .unwrap();
    format!("/api/contacts/{id}/messages")
}

async fn modules(app: &Router, cookie: &str) -> Value {
    get(app, cookie, "/api/me").await.1["modules"].clone()
}

#[sqlx::test]
async fn sin_mensajes_la_clinica_ni_los_ve_ni_los_envia_ni_los_recibe(pool: PgPool) {
    let app = demo(&pool).await;
    let path = ana(&pool).await;
    let elena = login(&app, "elena").await;
    let lucia = login(&app, "lucia").await;
    let hello = json!({ "body": "Hola" });
    assert_eq!(
        post(&app, &lucia, &path, hello.clone()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        post(&app, "", "/api/demo/texts", hello.clone()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(get(&app, &lucia, "/api/tasks").await.1["unread"], 1);
    assert_eq!(modules(&app, &lucia).await, json!(["fax", "texting"]));

    let clinic = jacaranda(&app, &elena).await;
    assert_eq!(clinic["modules"], json!(["fax", "texting"]));
    assert_eq!(
        switch(&app, &elena, &clinic, json!(["fax"])).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(jacaranda(&app, &elena).await["modules"], json!(["fax"]));

    // Lucía solo atiende esa clínica; Elena dirige otras que siguen usándolos.
    assert_eq!(modules(&app, &lucia).await, json!(["fax"]));
    assert_eq!(modules(&app, &elena).await, json!(["fax", "texting"]));
    for cookie in [&lucia, &elena] {
        assert_eq!(get(&app, cookie, "/api/conversations").await.1, json!([]));
        assert_eq!(get(&app, cookie, "/api/tasks").await.1["unread"], 0);
        assert_eq!(
            post(&app, cookie, &path, hello.clone()).await.0,
            StatusCode::NOT_FOUND
        );
        let open = post(&app, cookie, &format!("{path}/open"), json!({}))
            .await
            .0;
        assert_eq!(open, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        post(&app, "", "/api/demo/texts", hello.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    // Ni la ficha ni la llamada por devolver ofrecen escribir.
    let (_, contacts) = get(&app, &lucia, "/api/contacts").await;
    assert!(
        contacts
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["texts"] == false)
    );
    let (_, contacts) = get(&app, &elena, "/api/contacts").await;
    let with = contacts
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["texts"] == true);
    assert_eq!(with.count(), contacts.as_array().unwrap().len() - 3);

    // Al volver a encenderlos, la conversación sigue donde estaba.
    assert_eq!(
        switch(&app, &elena, &clinic, json!(["fax", "texting"])).await,
        StatusCode::NO_CONTENT
    );
    let (_, thread) = post(&app, &lucia, &format!("{path}/open"), json!({})).await;
    assert_eq!(thread["messages"].as_array().unwrap().len(), 2);
}

#[sqlx::test]
async fn solo_direccion_enciende_o_apaga_y_queda_anotado(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let marcos = login(&app, "marcos").await;
    let seen = jacaranda(&app, &marcos).await;
    assert_eq!(seen["can_set_modules"], false);
    assert_eq!(jacaranda(&app, &elena).await["can_set_modules"], true);

    assert_eq!(
        switch(&app, &marcos, &seen, json!(["fax"])).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        jacaranda(&app, &marcos).await["modules"],
        json!(["fax", "texting"])
    );
    // Supervisión sigue guardando lo suyo si no toca las partes.
    let mut closed = seen.clone();
    closed["closed_days"] = json!(["2026-12-31"]);
    assert_eq!(
        switch(&app, &marcos, &closed, json!(["fax", "texting"])).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        switch(&app, &marcos, &closed, json!(["inventada"])).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    assert_eq!(
        switch(&app, &elena, &closed, json!(["fax"])).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        switch(&app, &elena, &closed, json!(["fax", "texting"])).await,
        StatusCode::NO_CONTENT
    );
    let (_, activity) = get(&app, &marcos, "/api/activity?kind=settings").await;
    let told: Vec<_> = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["person"].as_str().unwrap(), entry["changed"].clone()))
        .collect();
    assert_eq!(
        told,
        [
            ("Elena Duarte", json!(["texting_on"])),
            ("Elena Duarte", json!(["texting_off"])),
            ("Marcos Vidal", json!(["closed_days"])),
        ]
    );
}
