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
    // El mensaje es el que sale solo por la llamada perdida.
    assert_eq!(seen, ["correction", "message", "task", "task"]);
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
    assert_eq!(activity(&app, &marcos, "?contact=%20").await.len(), 5);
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

    let body = |record: bool, menu: bool, days: &Value, closed: Value| json!({ "days": days, "closed_days": closed, "menu": menu, "record": record, "modules": ["fax", "texting"], "fax_email": start["fax_email"], "voicemail_email": start["voicemail_email"], "report_email": start["report_email"] });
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
    assert_eq!(kinds(&activity(&app, &jordan, "").await), ["sign_in"]);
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
        "INSERT INTO messages (organization_id, location_id, contact_id, body, at, status)
         SELECT organization_id, location_id, id, 'Texto privado', now(), 'received' FROM contacts, generate_series(1, 201)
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

#[sqlx::test]
async fn quedan_anotadas_las_entradas_las_fichas_y_el_dinero(pool: PgPool) {
    let app = demo(&pool).await;
    let ana = id(&pool, ANA).await;
    let clinic = id(&pool, JACARANDA).await;
    let lucia = login(&app, "lucia").await;
    let (status, _, _) = common::try_login(&app, "marcos@demo.example", "no es esta").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Abrir dos veces la misma ficha seguida cuenta una.
    let file = format!("/api/contacts/{ana}");
    let thread = format!("/api/contacts/{ana}/messages/open");
    for _ in 0..2 {
        assert_eq!(get(&app, &lucia, &file).await.0, StatusCode::OK);
    }
    assert_eq!(
        post(&app, &lucia, &thread, json!({})).await.0,
        StatusCode::OK
    );
    post(
        &app,
        "",
        "/api/demo/clock/advance",
        json!({ "seconds": 3600 }),
    )
    .await;
    assert_eq!(get(&app, &lucia, &file).await.0, StatusCode::OK);

    let elena = login(&app, "elena").await;
    // Una ficha de otra clínica no se abre, así que tampoco se anota.
    let other = id(
        &pool,
        "SELECT c.id::text FROM contacts c JOIN phone_lines p ON p.location_id = c.location_id
         WHERE p.number = '8002' LIMIT 1",
    )
    .await;
    let other = format!("/api/contacts/{other}");
    assert_eq!(get(&app, &lucia, &other).await.0, StatusCode::NOT_FOUND);
    let path = format!("/api/offer/{clinic}");
    for cents in [12_300, 12_300] {
        let cost = json!({ "current_cents": cents, "proposed_cents": null });
        let (status, ..) = send(&app, &elena, "PUT", &path, Some(cost)).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    let seen = activity(&app, &elena, "").await;
    let count = |kind: &str, person: &str| {
        seen.iter()
            .filter(|entry| entry["kind"] == kind && entry["person"] == person)
            .count()
    };
    assert_eq!(count("view", "Lucía Ferrer"), 2);
    assert_eq!(count("sign_in", "Lucía Ferrer"), 1);
    assert_eq!(count("sign_in", "Elena Duarte"), 1);
    assert_eq!(count("sign_in", "Marcos Vidal"), 0);
    assert_eq!(count("cost", "Elena Duarte"), 1);
    assert_eq!(count("rejected", "Marcos Vidal"), 1);
    assert_eq!(seen.len(), 6);

    // Supervisión ve quién abre las fichas de su clínica, pero no entradas ni dinero.
    let marcos = login(&app, "marcos").await;
    assert_eq!(kinds(&activity(&app, &marcos, "").await), ["view", "view"]);
    for kind in ["sign_in", "rejected", "list", "cost", "import", "listen"] {
        let hidden = activity(&app, &marcos, &format!("?kind={kind}")).await;
        assert!(hidden.is_empty(), "{kind}");
    }
    // El registro sigue aunque se borre el contacto.
    sqlx::query("DELETE FROM contacts WHERE id = $1::uuid")
        .bind(&ana)
        .execute(&pool)
        .await
        .unwrap();
    let left = activity(&app, &elena, "?kind=view").await;
    assert_eq!((left.len(), &left[0]["contact"]), (2, &Value::Null));
}

#[sqlx::test]
async fn se_anota_quien_consulta_una_lista_pero_no_un_correo_desconocido(pool: PgPool) {
    let app = demo(&pool).await;
    common::try_login(&app, "nadie@demo.example", "no es esta").await;
    let lucia = login(&app, "lucia").await;
    for path in ["/api/contacts", "/api/contacts", "/api/calls"] {
        assert_eq!(get(&app, &lucia, path).await.0, StatusCode::OK);
    }
    // Marketing no puede ver contactos: no hay consulta que anotar.
    let nadia = login(&app, "nadia").await;
    assert_eq!(
        get(&app, &nadia, "/api/contacts").await.0,
        StatusCode::FORBIDDEN
    );

    let elena = login(&app, "elena").await;
    let mut lists: Vec<_> = activity(&app, &elena, "?kind=list")
        .await
        .iter()
        .map(|entry| (entry["person"].clone(), entry["list"].clone()))
        .collect();
    lists.sort_by_key(|(_, list)| list.to_string());
    assert_eq!(
        lists,
        [
            (json!("Lucía Ferrer"), json!("calls")),
            (json!("Lucía Ferrer"), json!("contacts"))
        ]
    );
    assert!(activity(&app, &elena, "?kind=rejected").await.is_empty());
    // Sin pedirlas no salen: quien consulta listas todo el día taparía lo demás.
    let usual = activity(&app, &elena, "").await;
    assert!(!kinds(&usual).contains(&"list"));
    let with_lists = activity(&app, &elena, "?lists=true").await;
    assert_eq!(with_lists.len(), usual.len() + 2);
}

#[sqlx::test]
async fn el_telefono_solo_recibe_el_nombre_de_quien_llama(pool: PgPool) {
    let app = demo(&pool).await;
    let phone: String = sqlx::query_scalar("SELECT phone FROM contacts WHERE id = $1::uuid")
        .bind(id(&pool, ANA).await)
        .fetch_one(&pool)
        .await
        .unwrap();
    let ask = json!({ "phone": phone });
    let lucia = login(&app, "lucia").await;
    let (status, body) = post(&app, &lucia, "/api/caller", ask.clone()).await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({ "name": "Ana Ejemplo" }))
    );
    let (_, body) = post(
        &app,
        &lucia,
        "/api/caller",
        json!({ "phone": "+10000000000" }),
    )
    .await;
    assert_eq!(body["name"], Value::Null);
    let nadia = login(&app, "nadia").await;
    assert_eq!(
        post(&app, &nadia, "/api/caller", ask.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(&app, "", "/api/caller", ask).await.0,
        StatusCode::UNAUTHORIZED
    );
    // Saber quién llama no es consultar la lista.
    let elena = login(&app, "elena").await;
    assert!(activity(&app, &elena, "?kind=list").await.is_empty());
}

#[sqlx::test]
async fn la_ficha_reune_llamadas_mensajes_y_gestiones_del_paciente(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let ana = id(&pool, ANA).await;
    let path = format!("/api/contacts/{ana}/events");
    assert_eq!(get(&app, &lucia, &path).await.1, json!([]));

    let call = json!({ "scenario": "no_answer" });
    let (_, call) = post(&app, &lucia, "/api/demo/calls", call).await;
    let act = format!("/api/tasks/{}/actions", call["id"].as_str().unwrap());
    let attempt = json!({ "action": "attempt", "result": "no_answer", "note": "Nota privada" });
    for body in [json!({ "action": "claim" }), attempt] {
        assert!(post(&app, &lucia, &act, body).await.0.is_success());
    }
    let text = json!({ "body": "¿Le llamamos mañana?" });
    let write = format!("/api/contacts/{ana}/messages");
    assert_eq!(
        post(&app, &lucia, &write, text).await.0,
        StatusCode::NO_CONTENT
    );

    let (status, events) = get(&app, &lucia, &path).await;
    assert_eq!(status, StatusCode::OK);
    let events = events.as_array().unwrap();
    let mut seen = kinds(events);
    assert_eq!(seen.pop(), Some("call"));
    seen.sort_unstable();
    // El de Lucía y el que salió solo. Ni quién abrió la ficha ni el texto de mensajes y notas.
    assert_eq!(seen, ["message", "message", "task", "task"]);
    let all = serde_json::to_string(events).unwrap();
    assert!(!all.contains("Nota privada") && !all.contains("mañana"));
    assert!(!all.contains("Recibimos"));
    assert!(events.iter().all(|event| event["contact"] == "Ana Ejemplo"));

    // Solo quien atiende su clínica, y queda anotado que la miró.
    for (name, expected) in [
        ("elena", StatusCode::OK),
        ("tomas", StatusCode::NOT_FOUND),
        ("jordan", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::FORBIDDEN),
        ("alex", StatusCode::FORBIDDEN),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(get(&app, &cookie, &path).await.0, expected, "{name}");
    }
    assert_eq!(get(&app, "", &path).await.0, StatusCode::UNAUTHORIZED);
    let elena = login(&app, "elena").await;
    let views = activity(&app, &elena, "?kind=view").await;
    let who: Vec<_> = views
        .iter()
        .map(|view| view["person"].as_str().unwrap())
        .collect();
    assert_eq!(who, ["Elena Duarte", "Lucía Ferrer"]);
}
