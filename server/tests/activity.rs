//! La actividad: quién hizo qué, en qué orden y quién puede verlo.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, send};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn activity(app: &Router, cookie: &str, query: &str) -> Vec<Value> {
    let (status, body) = get(app, cookie, &format!("/api/activity{query}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["more"], false);
    body["entries"].as_array().unwrap().clone()
}

fn kinds(entries: &[Value]) -> Vec<&str> {
    entries
        .iter()
        .map(|entry| entry["kind"].as_str().unwrap())
        .collect()
}

async fn id(pool: &PgPool, query: &'static str) -> String {
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

const JACARANDA: &str = "SELECT location_id::text FROM phone_lines WHERE number = '8001'";
const ANA: &str = "SELECT id::text FROM contacts WHERE name = 'Ana Ejemplo'";

#[sqlx::test]
async fn junta_lo_que_pasa_con_un_paciente_con_lo_ultimo_arriba(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let marcos = login(&app, "marcos").await;
    let call = json!({ "scenario": "no_answer" });
    let (status, call) = post(&app, &marcos, "/api/demo/calls", call).await;
    assert_eq!(status, StatusCode::OK);
    let call_id = call["id"].as_str().unwrap();
    let act = format!("/api/tasks/{call_id}/actions");
    let claim = json!({ "action": "claim" });
    let attempt = json!({ "action": "attempt", "result": "no_answer", "note": "Nota privada" });
    for body in [claim, attempt] {
        assert!(post(&app, &lucia, &act, body).await.0.is_success());
    }
    let correction = json!({ "outcome": "answered", "reason": "Sí hablaron" });
    let path = format!("/api/calls/{call_id}/corrections");
    assert!(post(&app, &marcos, &path, correction).await.0.is_success());

    let ana = activity(&app, &marcos, "?contact=ana").await;
    let mut seen = kinds(&ana);
    assert_eq!(seen.pop(), Some("call"));
    seen.sort_unstable();
    assert_eq!(seen, ["correction", "task", "task"]);
    let first = ana.last().unwrap();
    assert_eq!(
        (&first["call_id"], &first["person"], &first["contact"]),
        (&call["id"], &Value::Null, &json!("Ana Ejemplo"))
    );
    assert!(first["seconds"].as_i64().unwrap() > 0);
    assert!(
        ana.iter()
            .filter(|entry| entry["kind"] == "task")
            .all(|entry| entry["person"] == "Lucía Ferrer")
    );
    // Las notas no salen de la ficha.
    assert!(!json!(ana).to_string().contains("Nota privada"));
    assert_eq!(activity(&app, &marcos, "?contact=nadie").await.len(), 0);
    assert_eq!(activity(&app, &marcos, "?contact=%20").await.len(), 4);
    assert_eq!(
        kinds(&activity(&app, &marcos, "?kind=correction").await),
        ["correction"]
    );
}

#[sqlx::test]
async fn cada_cambio_de_ajustes_lleva_nombre(pool: PgPool) {
    let app = demo(&pool).await;
    let clinic = id(&pool, JACARANDA).await;
    let marcos = login(&app, "marcos").await;
    let elena = login(&app, "elena").await;
    let (_, list) = get(&app, &marcos, "/api/clinics").await;
    let start = list
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == clinic.as_str())
        .unwrap()
        .clone();

    let body = |record: bool, menu: bool, days: &Value, closed: Value| json!({ "days": days, "closed_days": closed, "menu": menu, "record": record });
    let same = body(false, false, &start["days"], start["closed_days"].clone());
    let recording = body(true, false, &start["days"], start["closed_days"].clone());
    let day = |weekday: u8| json!({ "weekday": weekday, "opens": "09:00", "closes": "17:00" });
    let other = body(false, true, &json!([day(2), day(1)]), json!(["2027-01-01"]));
    let sorted = body(false, true, &json!([day(1), day(2)]), json!(["2027-01-01"]));
    let path = format!("/api/clinics/{clinic}");
    // Guardar sin cambiar nada no deja rastro, tampoco con los días en otro orden.
    for (cookie, settings) in [
        (&marcos, same),
        (&marcos, recording),
        (&elena, other),
        (&elena, sorted),
    ] {
        let (status, ..) = send(&app, cookie, "PUT", &path, Some(settings)).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        post(
            &app,
            "",
            "/api/demo/clock/advance",
            json!({ "seconds": 60 }),
        )
        .await;
    }
    let changes = activity(&app, &marcos, "?kind=settings").await;
    let seen: Vec<_> = changes
        .iter()
        .map(|change| (&change["person"], &change["changed"]))
        .collect();
    assert_eq!(
        seen,
        [
            (
                &json!("Elena Duarte"),
                &json!(["record_off", "menu_on", "hours", "closed_days"])
            ),
            (&json!("Marcos Vidal"), &json!(["record_on"])),
        ]
    );
    assert_eq!(
        activity(&app, &elena, &format!("?location={clinic}"))
            .await
            .len(),
        2
    );
    // Nadie lo puede retocar, y reiniciar la demo lo limpia.
    sqlx::query("UPDATE settings_changes SET at = now()")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        post(&app, "", "/api/demo/reset", json!({}))
            .await
            .0
            .is_success()
    );
}

#[sqlx::test]
async fn solo_lo_ve_quien_dirige_y_solo_lo_de_sus_clinicas(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    assert!(
        post(&app, &elena, "/api/demo/morning", json!({}))
            .await
            .0
            .is_success()
    );
    let all = activity(&app, &elena, "").await;
    let (_, body) = get(&app, &elena, "/api/activity").await;
    assert_eq!(body["locations"].as_array().unwrap().len(), 17);

    let marcos = login(&app, "marcos").await;
    let (_, body) = get(&app, &marcos, "/api/activity").await;
    let own: Vec<_> = body["locations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].clone())
        .collect();
    assert_eq!(own, ["Clínica Jacaranda", "Clínica Magnolia"]);
    let entries = body["entries"].as_array().unwrap();
    assert!(!entries.is_empty() && entries.len() < all.len());
    assert!(entries.iter().all(|entry| own.contains(&entry["location"])));
    // Para elegir persona salen quienes trabajan allí, no los de otras clínicas ni marketing.
    let people: Vec<_> = body["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(people, ["Elena Duarte", "Lucía Ferrer", "Marcos Vidal"]);

    // La otra empresa no ve nada, ni pidiendo una clínica ajena.
    let jordan = login(&app, "jordan").await;
    let clinic = id(&pool, JACARANDA).await;
    assert!(activity(&app, &jordan, "").await.is_empty());
    assert!(
        activity(&app, &jordan, &format!("?location={clinic}"))
            .await
            .is_empty()
    );
    for name in ["lucia", "nadia", "alex"] {
        let cookie = login(&app, name).await;
        let (status, _) = get(&app, &cookie, "/api/activity").await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{name}");
    }
}

#[sqlx::test]
async fn si_hay_mas_de_las_que_caben_lo_dice_y_un_mensaje_no_enseña_su_texto(pool: PgPool) {
    let app = demo(&pool).await;
    let ana = id(&pool, ANA).await;
    sqlx::query(
        "INSERT INTO messages (organization_id, location_id, contact_id, body, at)
         SELECT organization_id, location_id, id, 'Texto privado', now() FROM contacts, generate_series(1, 201)
         WHERE id = $1::uuid",
    )
    .bind(&ana)
    .execute(&pool)
    .await
    .unwrap();
    let marcos = login(&app, "marcos").await;
    let (_, body) = get(&app, &marcos, "/api/activity").await;
    assert_eq!(
        (&body["more"], body["entries"].as_array().unwrap().len()),
        (&json!(true), 200)
    );
    assert!(!body.to_string().contains("Texto privado"));
}
