//! El informe de la semana, las etiquetas de cita y el correo de los lunes.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, send};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn call(app: &Router, scenario: &str, number: Option<&str>) -> String {
    let body = json!({ "scenario": scenario, "number": number });
    let (status, call) = post(app, "", "/api/demo/calls", body).await;
    assert_eq!(status, StatusCode::OK);
    call["id"].as_str().unwrap().to_owned()
}

async fn tag(app: &Router, cookie: &str, call: &str, tags: Value) -> StatusCode {
    let path = format!("/api/calls/{call}/tags");
    send(app, cookie, "PUT", &path, Some(json!({ "tags": tags })))
        .await
        .0
}

async fn days(app: &Router, count: usize) {
    for _ in 0..count {
        let step = json!({ "seconds": 86_400 });
        assert_eq!(
            post(app, "", "/api/demo/clock/advance", step).await.0,
            StatusCode::OK
        );
    }
}

async fn emails(app: &Router) -> Vec<Value> {
    get(app, "", "/api/demo/emails")
        .await
        .1
        .as_array()
        .unwrap()
        .clone()
}

/// Tres llamadas en Jacaranda: una del anuncio, contestada; una perdida con cita agendada después;
/// y un mensaje de voz de la ficha de Google.
async fn busy_week(app: &Router, lucia: &str) {
    let answered = call(app, "answered", Some("+19365550101")).await;
    let missed = call(app, "no_answer", None).await;
    call(app, "voicemail", Some("+14095550101")).await;
    assert_eq!(
        tag(app, lucia, &answered, json!(["appointment_requested"])).await,
        StatusCode::NO_CONTENT
    );
    let path = format!("/api/tasks/{missed}/actions");
    for action in [
        json!({ "action": "claim" }),
        json!({ "action": "attempt", "result": "contacted", "note": null }),
        json!({ "action": "book", "at": "2026-12-18T16:00:00Z" }),
    ] {
        assert_eq!(
            post(app, lucia, &path, action.clone()).await.0,
            StatusCode::OK,
            "{action}"
        );
    }
}

#[sqlx::test]
async fn el_informe_suma_la_semana_de_una_clinica(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    busy_week(&app, &lucia).await;
    let hello = json!({ "body": "Hola" });
    let ana: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM contacts WHERE phone = '+17135550100'")
            .fetch_one(&pool)
            .await
            .unwrap();
    post(
        &app,
        &lucia,
        &format!("/api/contacts/{ana}/messages"),
        hello,
    )
    .await;

    let marcos = login(&app, "marcos").await;
    let (status, report) = get(&app, &marcos, "/api/reports/weekly").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        report["clinics"],
        json!([
            { "id": report["location_id"], "name": "Clínica Jacaranda" },
            { "id": report["clinics"][1]["id"], "name": "Clínica Magnolia" },
        ])
    );
    // La demo empieza el miércoles 16 de diciembre.
    assert_eq!(
        (&report["week"], &report["current_week"]),
        (&json!("2026-12-14"), &json!("2026-12-14"))
    );
    let totals = [
        "calls",
        "answered",
        "lost",
        "abandoned",
        "first_time",
        "outbound",
        "texts",
        "requested",
        "booked",
    ];
    assert_eq!(
        totals.map(|key| report[key].as_i64().unwrap()),
        [3, 1, 2, 1, 3, 0, 1, 1, 1]
    );
    assert_eq!(
        report["sources"],
        json!([
            { "source": "google_ads", "calls": 1, "lost": 0, "booked": 0 },
            { "source": "google_profile", "calls": 1, "lost": 1, "booked": 0 },
            // La perdida acabó en cita desde la bandeja.
            { "source": null, "calls": 1, "lost": 1, "booked": 1 },
        ])
    );
    assert_eq!(report["people"], json!([]));

    // La otra clínica y la semana anterior, vacías.
    let magnolia = report["clinics"][1]["id"].as_str().unwrap();
    for path in [
        format!("/api/reports/weekly?location_id={magnolia}"),
        "/api/reports/weekly?week=2026-12-07".to_owned(),
    ] {
        let (_, empty) = get(&app, &marcos, &path).await;
        assert_eq!(
            (&empty["calls"], &empty["sources"]),
            (&json!(0), &json!([])),
            "{path}"
        );
    }
    // Nada del informe dice quién llamó.
    let text = report.to_string();
    assert!(!text.contains("Ana") && !text.contains("5550100"));
}

#[sqlx::test]
async fn el_informe_lo_ve_quien_dirige_supervisa_o_lleva_el_marketing(pool: PgPool) {
    let app = demo(&pool).await;
    for (name, expected, clinics) in [
        ("elena", StatusCode::OK, 17),
        ("nadia", StatusCode::OK, 17),
        ("marcos", StatusCode::OK, 2),
        ("lucia", StatusCode::FORBIDDEN, 0),
        ("alex", StatusCode::FORBIDDEN, 0),
    ] {
        let cookie = login(&app, name).await;
        let (status, report) = get(&app, &cookie, "/api/reports/weekly").await;
        assert_eq!(status, expected, "{name}");
        if clinics > 0 {
            assert_eq!(
                report["clinics"].as_array().unwrap().len(),
                clinics,
                "{name}"
            );
        }
    }
    assert_eq!(
        get(&app, "", "/api/reports/weekly").await.0,
        StatusCode::UNAUTHORIZED
    );
    let marcos = login(&app, "marcos").await;
    let elena = login(&app, "elena").await;
    let (_, all) = get(&app, &elena, "/api/reports/weekly").await;
    let third = all["clinics"][2]["id"].as_str().unwrap();
    for (path, expected) in [
        (
            format!("/api/reports/weekly?location_id={third}"),
            StatusCode::NOT_FOUND,
        ),
        // Un miércoles, y una semana que no ha llegado.
        (
            "/api/reports/weekly?week=2026-12-16".into(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "/api/reports/weekly?week=2026-12-21".into(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        assert_eq!(get(&app, &marcos, &path).await.0, expected, "{path}");
    }
}

#[sqlx::test]
async fn las_etiquetas_las_pone_quien_ve_la_llamada_y_salen_en_la_lista(pool: PgPool) {
    let app = demo(&pool).await;
    let id = call(&app, "answered", None).await;
    let lucia = login(&app, "lucia").await;
    let tags = |list: Value| list[0]["tags"].clone();
    assert_eq!(tags(get(&app, &lucia, "/api/calls").await.1), json!([]));
    let both = json!(["appointment_booked", "appointment_requested"]);
    assert_eq!(tag(&app, &lucia, &id, both).await, StatusCode::NO_CONTENT);
    // Siempre en el mismo orden: primero la pidió, luego quedó agendada.
    assert_eq!(
        tags(get(&app, &lucia, "/api/calls").await.1),
        json!(["appointment_requested", "appointment_booked"])
    );
    // Quien la puso primero es quien consta, aunque otra persona guarde lo mismo.
    let marcos = login(&app, "marcos").await;
    let only = json!(["appointment_requested"]);
    assert_eq!(
        tag(&app, &marcos, &id, only.clone()).await,
        StatusCode::NO_CONTENT
    );
    let by: Vec<(String, String)> =
        sqlx::query_as("SELECT g.tag, u.name FROM call_tags g JOIN users u ON u.id = g.user_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        by,
        [("appointment_requested".into(), "Lucía Ferrer".into())]
    );

    for (name, expected) in [
        ("tomas", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::FORBIDDEN),
        ("alex", StatusCode::FORBIDDEN),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(
            tag(&app, &cookie, &id, only.clone()).await,
            expected,
            "{name}"
        );
    }
    assert_eq!(
        tag(&app, &lucia, &id, json!(["otra"])).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[sqlx::test]
async fn el_lunes_llega_por_correo_el_informe_de_la_semana_y_solo_una_vez(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    busy_week(&app, &lucia).await;
    // De miércoles a domingo no llega nada.
    days(&app, 4).await;
    assert_eq!(emails(&app).await.len(), 0);
    days(&app, 1).await;
    days(&app, 1).await;
    let sent = emails(&app).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&sent[0]["recipient"], &sent[0]["subject"]),
        (
            &json!("recepcion@demo.example"),
            &json!("Informe semanal de Clínica Jacaranda")
        )
    );
    let body = sent[0]["body"].as_str().unwrap();
    assert!(body.starts_with(
        "Semana del 14 dic 2026 al 20 dic 2026\n\nLlamadas recibidas: 3 (contestadas 1, perdidas 2)"
    ));
    assert!(body.contains("Citas pedidas: 1. Agendadas: 1"));
    assert!(body.contains("- Anuncios de Google: 1\n- Ficha de Google: 1\n- Otros números: 1"));
    assert!(!body.contains("Ana"));

    // A la semana siguiente, el siguiente.
    days(&app, 7).await;
    let sent = emails(&app).await;
    assert_eq!(sent.len(), 2);
    assert!(
        sent[0]["body"]
            .as_str()
            .unwrap()
            .starts_with("Semana del 21 dic 2026 al 27 dic 2026\n\nLlamadas recibidas: 0")
    );
}

#[sqlx::test]
async fn quien_pide_el_informe_recibe_el_primero_el_lunes_siguiente(pool: PgPool) {
    let app = demo(&pool).await;
    let marcos = login(&app, "marcos").await;
    let (_, clinics) = get(&app, &marcos, "/api/clinics").await;
    let magnolia = &clinics[1];
    assert_eq!(
        (&clinics[0]["report_email"], &magnolia["report_email"]),
        (&json!("recepcion@demo.example"), &Value::Null)
    );
    let mut body = magnolia.clone();
    body["report_email"] = json!(" direccion@demo.example ");
    let path = format!("/api/clinics/{}", magnolia["id"].as_str().unwrap());
    assert_eq!(
        send(&app, &marcos, "PUT", &path, Some(body.clone()))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let (_, activity) = get(&app, &marcos, "/api/activity").await;
    assert_eq!(activity["entries"][0]["changed"], json!(["report_email"]));
    body["report_email"] = json!("no es un correo");
    assert_eq!(
        send(&app, &marcos, "PUT", &path, Some(body)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Nada de la semana en la que nadie lo esperaba.
    days(&app, 1).await;
    assert_eq!(emails(&app).await.len(), 0);
    days(&app, 5).await;
    let to: Vec<_> = emails(&app)
        .await
        .iter()
        .map(|email| email["recipient"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(to.len(), 2);
    assert!(to.contains(&"direccion@demo.example".to_owned()));

    // En la demo se puede pedir el de lo que va de semana sin esperar.
    assert_eq!(
        post(&app, "", "/api/demo/report", Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(emails(&app).await.len(), 3);
}

#[sqlx::test]
async fn poner_y_quitar_una_etiqueta_queda_en_la_actividad(pool: PgPool) {
    let app = demo(&pool).await;
    let id = call(&app, "answered", None).await;
    let lucia = login(&app, "lucia").await;
    let requested = json!(["appointment_requested"]);
    assert_eq!(
        tag(&app, &lucia, &id, requested.clone()).await,
        StatusCode::NO_CONTENT
    );
    // Guardar lo mismo otra vez no anota nada.
    assert_eq!(
        tag(&app, &lucia, &id, requested).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        tag(&app, &lucia, &id, json!([])).await,
        StatusCode::NO_CONTENT
    );

    let elena = login(&app, "elena").await;
    let (_, activity) = get(&app, &elena, "/api/activity?kind=call_tag").await;
    let told: Vec<_> = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["person"].as_str().unwrap(),
                entry["contact"].as_str().unwrap(),
                entry["tag"].as_str().unwrap(),
                entry["removed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(told.len(), 2, "{activity}");
    assert!(told.contains(&(
        "Lucía Ferrer",
        "Ana Ejemplo",
        "appointment_requested",
        false
    )));
    assert!(told.contains(&("Lucía Ferrer", "Ana Ejemplo", "appointment_requested", true)));
    // Quien no ve esa clínica tampoco ve sus etiquetas.
    let tomas = login(&app, "tomas").await;
    let (status, other) = get(&app, &tomas, "/api/activity?kind=call_tag").await;
    assert!(status != StatusCode::OK || other["entries"].as_array().unwrap().is_empty());
}

#[sqlx::test]
async fn el_informe_cuenta_las_citas_si_la_clinica_usa_la_agenda(pool: PgPool) {
    let app = demo(&pool).await;
    let marcos = login(&app, "marcos").await;
    let (_, report) = get(&app, &marcos, "/api/reports/weekly").await;
    assert_eq!(report["appointments"], Value::Null);

    sqlx::query("INSERT INTO location_modules (location_id, module) VALUES ('00000000-0000-0001-0000-000000000001', 'appointments')")
        .execute(&pool)
        .await
        .unwrap();
    let lucia = login(&app, "lucia").await;
    let (_, report) = get(&app, &marcos, "/api/reports/weekly").await;
    assert_eq!(
        report["appointments"],
        json!({ "from_calls": 0, "without_call": 0, "attended": 0, "missed": 0, "cancelled": 0, "unmarked": 0 })
    );

    let patients: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT id FROM contacts WHERE location_id = '00000000-0000-0001-0000-000000000001' ORDER BY name LIMIT 3",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let now: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now FROM demo_clock")
        .fetch_one(&pool)
        .await
        .unwrap();
    let at = |hours: i64| (now + chrono::TimeDelta::hours(hours)).to_rfc3339();
    let from_ad = call(&app, "answered", Some("+19365550101")).await;
    let path = "/api/clinics/00000000-0000-0001-0000-000000000001/appointments";
    // Una del mostrador a la que no vino, otra del anuncio para mañana y otra que ya pasó sin marcar.
    let (_, desk) = post(
        &app,
        &lucia,
        path,
        json!({ "contact_id": patients[0], "starts_at": at(-3), "minutes": 30 }),
    )
    .await;
    let status = format!(
        "/api/appointments/{}/status",
        desk["appointment"]["id"].as_str().unwrap()
    );
    assert_eq!(
        send(
            &app,
            &lucia,
            "PUT",
            &status,
            Some(json!({ "status": "missed" }))
        )
        .await
        .0,
        StatusCode::OK
    );
    post(&app, &lucia, path, json!({ "contact_id": patients[1], "starts_at": at(20), "minutes": 30, "call_id": from_ad })).await;
    post(
        &app,
        &lucia,
        path,
        json!({ "contact_id": patients[2], "starts_at": at(-1), "minutes": 30 }),
    )
    .await;

    let (_, report) = get(&app, &marcos, "/api/reports/weekly").await;
    assert_eq!(
        report["appointments"],
        json!({ "from_calls": 1, "without_call": 2, "attended": 0, "missed": 1, "cancelled": 0, "unmarked": 1 })
    );
    assert_eq!(report["booked"], 1);
    assert_eq!(
        report["sources"],
        json!([{ "source": "google_ads", "calls": 1, "lost": 0, "booked": 1 }])
    );
    // Sigue sin decir de quién son las citas.
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM contacts WHERE id = ANY($1)")
        .bind(&patients)
        .fetch_all(&pool)
        .await
        .unwrap();
    let text = report.to_string();
    assert!(
        names.iter().all(|name| !text.contains(name.as_str())),
        "{text}"
    );
}
