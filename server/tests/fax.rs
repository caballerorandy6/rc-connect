//! Fax: lo que llega y lo que sale, quién lo ve, y el rastro que deja abrirlo.

mod common;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use common::{demo, get, login, post, send};
use rc_connect::fax::demo_pdf;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn clinic(app: &Router, elena: &str, name: &str) -> Value {
    let (_, list) = get(app, elena, "/api/clinics").await;
    let found = list.as_array().unwrap().iter();
    found
        .clone()
        .find(|clinic| clinic["location"] == name)
        .unwrap()
        .clone()
}

async fn arrive(app: &Router) {
    let (status, _) = post(app, "", "/api/demo/faxes", json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

async fn fax_out(
    app: &Router,
    cookie: &str,
    clinic: &Value,
    query: &str,
    document: Vec<u8>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/clinics/{}/faxes?{query}",
            clinic["id"].as_str().unwrap()
        ))
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/pdf")
        .body(Body::from(document))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn open(app: &Router, cookie: &str, id: &Value) -> (StatusCode, String, Vec<u8>) {
    let request = Request::builder()
        .uri(format!("/api/faxes/{}/file", id.as_str().unwrap()))
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let kind = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, kind, bytes.to_vec())
}

async fn kinds(app: &Router, cookie: &str, path: &str) -> Vec<String> {
    let (status, body) = get(app, cookie, path).await;
    assert_eq!(status, StatusCode::OK);
    let entries = body.get("entries").unwrap_or(&body).as_array().unwrap();
    entries
        .iter()
        .map(|entry| {
            format!(
                "{} {}",
                entry["kind"].as_str().unwrap(),
                entry["person"].as_str().unwrap_or("-")
            )
        })
        .collect()
}

fn pdf() -> Vec<u8> {
    demo_pdf(&[&["Una hoja"]])
}

#[sqlx::test]
async fn un_fax_llega_avisa_por_correo_sin_datos_y_abrirlo_deja_rastro(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    arrive(&app).await;
    assert_eq!(get(&app, &lucia, "/api/tasks").await.1["unread_faxes"], 1);
    let (status, list) = get(&app, &lucia, "/api/faxes").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list["clinics"],
        json!([{ "id": list["faxes"][0]["location_id"], "name": "Clínica Jacaranda", "number": "+18325550101" }])
    );
    let fax = &list["faxes"][0];
    assert_eq!(
        (
            &fax["incoming"],
            &fax["pages"],
            &fax["status"],
            &fax["is_read"],
            &fax["person"]
        ),
        (
            &json!(true),
            &json!(2),
            &json!("received"),
            &json!(false),
            &Value::Null
        )
    );

    let (_, emails) = get(&app, "", "/api/demo/emails").await;
    assert_eq!(emails.as_array().unwrap().len(), 1);
    assert_eq!(emails[0]["recipient"], "recepcion@demo.example");
    assert_eq!(emails[0]["subject"], "Fax nuevo en Clínica Jacaranda");
    let text = emails[0].to_string();
    assert!(
        !text.contains("Ana") && !text.contains("+1713555"),
        "{text}"
    );

    // Guardado no se puede leer; al abrirlo vuelve entero.
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT sealed FROM faxes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        !sealed
            .windows(4)
            .any(|part| part == b"%PDF" || part == b"Labo")
    );
    let (status, kind, document) = open(&app, &lucia, &fax["id"]).await;
    assert_eq!((status, kind.as_str()), (StatusCode::OK, "application/pdf"));
    assert!(
        document.starts_with(b"%PDF-") && document.windows(11).any(|part| part == b"Laboratorio")
    );
    assert_eq!(get(&app, &lucia, "/api/tasks").await.1["unread_faxes"], 0);
    assert_eq!(
        get(&app, &lucia, "/api/faxes").await.1["faxes"][0]["is_read"],
        true
    );

    let elena = login(&app, "elena").await;
    let seen = kinds(&app, &elena, "/api/activity").await;
    assert!(seen.contains(&"fax -".to_owned()), "{seen:?}");
    assert!(
        seen.contains(&"fax_open Lucía Ferrer".to_owned()),
        "{seen:?}"
    );
    // Marketing no ve faxes, y sin sesión tampoco se abren.
    let nadia = login(&app, "nadia").await;
    assert_eq!(
        get(&app, &nadia, "/api/faxes").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        open(&app, &nadia, &fax["id"]).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(open(&app, "", &fax["id"]).await.0, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn enviar_un_fax_lo_guarda_y_dice_si_llego(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let lucia = login(&app, "lucia").await;
    let jacaranda = clinic(&app, &elena, "Clínica Jacaranda").await;
    let magnolia = clinic(&app, &elena, "Clínica Magnolia").await;
    assert_eq!(jacaranda["fax_number"], "+18325550101");

    let (status, sent) = fax_out(&app, &lucia, &jacaranda, "to=(713)%20555-0142", pdf()).await;
    assert_eq!((status, &sent["status"]), (StatusCode::OK, &json!("sent")));
    let (status, busy) = fax_out(&app, &lucia, &jacaranda, "to=%2B17135550199", pdf()).await;
    assert_eq!(
        (status, &busy["status"]),
        (StatusCode::OK, &json!("failed"))
    );
    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    let rows: Vec<_> = list["faxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fax| {
            (
                fax["number"].clone(),
                fax["status"].clone(),
                fax["person"].clone(),
                fax["pages"].clone(),
            )
        })
        .collect();
    assert_eq!(rows.len(), 2);
    assert!(rows.contains(&(
        json!("+17135550142"),
        json!("sent"),
        json!("Lucía Ferrer"),
        json!(1)
    )));
    assert!(rows.contains(&(
        json!("+17135550199"),
        json!("failed"),
        json!("Lucía Ferrer"),
        json!(1)
    )));
    // Lo enviado no cuenta como pendiente de leer, y quien lo envió puede volver a abrirlo.
    assert_eq!(get(&app, &lucia, "/api/tasks").await.1["unread_faxes"], 0);
    assert_eq!(open(&app, &lucia, &sent["id"]).await.2, pdf());

    for (query, document) in [
        ("to=%2B17135550142", b"GIF89a no es un PDF".to_vec()),
        ("to=555", pdf()),
        (
            "to=%2B17135550142&contact=00000000-0000-0000-0000-000000000000",
            pdf(),
        ),
    ] {
        let (status, _) = fax_out(&app, &lucia, &jacaranda, query, document).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
    }
    // Lucía no atiende Magnolia.
    let (status, _) = fax_out(&app, &lucia, &magnolia, "to=%2B17135550142", pdf()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let too_big = [pdf(), vec![b' '; 10 * 1024 * 1024 + 2048]].concat();
    let (status, _) = fax_out(&app, &lucia, &jacaranda, "to=%2B17135550142", too_big).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        get(&app, &lucia, "/api/faxes").await.1["faxes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[sqlx::test]
async fn un_fax_se_archiva_en_la_ficha_de_un_paciente_de_esa_clinica(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    arrive(&app).await;
    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    let path = format!(
        "/api/faxes/{}/contact",
        list["faxes"][0]["id"].as_str().unwrap()
    );
    let ana: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM contacts WHERE phone = '+17135550100'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let other: uuid::Uuid = sqlx::query_scalar(
        "SELECT c.id FROM contacts c JOIN locations l ON l.id = c.location_id
         WHERE l.name = 'Clínica Magnolia' LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let file = |contact: Value| {
        send(
            &app,
            &lucia,
            "PUT",
            &path,
            Some(json!({ "contact_id": contact })),
        )
    };
    assert_eq!(file(json!(other)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(file(json!(ana)).await.0, StatusCode::NO_CONTENT);
    assert_eq!(file(json!(ana)).await.0, StatusCode::NO_CONTENT);
    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    assert_eq!(list["faxes"][0]["contact"], "Ana Ejemplo");
    let history = kinds(&app, &lucia, &format!("/api/contacts/{ana}/events")).await;
    assert_eq!(history, ["fax -"]);

    assert_eq!(file(Value::Null).await.0, StatusCode::NO_CONTENT);
    let history = kinds(&app, &lucia, &format!("/api/contacts/{ana}/events")).await;
    assert!(history.is_empty(), "{history:?}");
    let elena = login(&app, "elena").await;
    let filed: Vec<_> = kinds(&app, &elena, "/api/activity")
        .await
        .into_iter()
        .filter(|kind| kind.starts_with("fax_filed"))
        .collect();
    assert_eq!(filed, ["fax_filed Lucía Ferrer", "fax_filed Lucía Ferrer"]);
}

#[sqlx::test]
async fn sin_fax_la_clinica_ni_lo_ve_ni_lo_envia_ni_lo_abre(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let lucia = login(&app, "lucia").await;
    arrive(&app).await;
    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    let id = list["faxes"][0]["id"].clone();
    assert_eq!(
        get(&app, &lucia, "/api/me").await.1["modules"],
        json!(["fax", "texting"])
    );

    let jacaranda = clinic(&app, &elena, "Clínica Jacaranda").await;
    let path = format!("/api/clinics/{}", jacaranda["id"].as_str().unwrap());
    let mut settings = json!({
        "days": jacaranda["days"], "closed_days": jacaranda["closed_days"], "menu": jacaranda["menu"],
        "record": jacaranda["record"], "modules": ["texting"], "fax_email": jacaranda["fax_email"],
        "voicemail_email": jacaranda["voicemail_email"],
        "report_email": jacaranda["report_email"],
    });
    assert_eq!(
        send(&app, &elena, "PUT", &path, Some(settings.clone()))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        get(&app, &lucia, "/api/me").await.1["modules"],
        json!(["texting"])
    );
    assert_eq!(
        get(&app, &lucia, "/api/faxes").await.1,
        json!({ "clinics": [], "faxes": [] })
    );
    assert_eq!(get(&app, &lucia, "/api/tasks").await.1["unread_faxes"], 0);
    assert_eq!(open(&app, &lucia, &id).await.0, StatusCode::NOT_FOUND);
    let (status, _) = fax_out(&app, &lucia, &jacaranda, "to=%2B17135550142", pdf()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // El siguiente fax de la demo va a otra clínica: a esta ya no le llega nada.
    arrive(&app).await;
    let (_, all) = get(&app, &elena, "/api/faxes").await;
    assert_eq!(all["faxes"].as_array().unwrap().len(), 1);
    assert_eq!(all["faxes"][0]["location"], "Clínica Magnolia");

    // Al volver a encenderlo, lo que había sigue ahí. El correo de aviso lo cambia también supervisión.
    settings["modules"] = json!(["fax", "texting"]);
    settings["fax_email"] = json!("no es un correo");
    assert_eq!(
        send(&app, &elena, "PUT", &path, Some(settings.clone()))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    settings["fax_email"] = json!(" otra@demo.example ");
    // Y pide que el aviso no lleve el documento, que de fábrica va adjunto.
    assert_eq!(jacaranda["fax_attach"], true);
    settings["fax_attach"] = json!(false);
    assert_eq!(
        send(&app, &elena, "PUT", &path, Some(settings)).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        clinic(&app, &elena, "Clínica Jacaranda").await["fax_attach"],
        false
    );
    assert_eq!(
        clinic(&app, &elena, "Clínica Jacaranda").await["fax_email"],
        "otra@demo.example"
    );
    assert_eq!(
        get(&app, &lucia, "/api/faxes").await.1["faxes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (_, activity) = get(&app, &elena, "/api/activity?kind=settings").await;
    assert_eq!(
        activity["entries"][0]["changed"],
        json!(["fax_on", "fax_email", "fax_attach_off"])
    );
    assert_eq!(activity["entries"][1]["changed"], json!(["fax_off"]));
}
