//! La bandeja con base de datos real, incluida la carrera entre dos personas.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post};
use rc_connect::{
    call_log::{CallRef, record},
    calls::{Event, EventKind},
    clock,
    simulator::Scenario,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Simula una llamada y devuelve la dirección de su tarea.
async fn simulate(app: &Router, scenario: Scenario) -> String {
    let (status, call) = post(app, "", "/api/demo/calls", json!({ "scenario": scenario })).await;
    assert_eq!(status, StatusCode::OK);
    format!("/api/tasks/{}", call["id"].as_str().unwrap())
}

async fn act(app: &Router, cookie: &str, task: &str, action: Value) -> (StatusCode, Value) {
    post(app, cookie, &format!("{task}/actions"), action).await
}

async fn advance(app: &Router, seconds: i64) {
    let (status, _) = post(
        app,
        "",
        "/api/demo/clock/advance",
        json!({ "seconds": seconds }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

fn actions(task: &Value) -> Vec<&str> {
    let history = task["history"].as_array().unwrap();
    history
        .iter()
        .map(|event| event["change"]["action"].as_str().unwrap())
        .collect()
}

#[sqlx::test]
async fn cada_llamada_sin_contacto_deja_una_tarea(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    for (scenario, kind) in [
        (Scenario::Answered, None),
        (Scenario::Busy, Some("callback")),
        (Scenario::NoAnswer, Some("callback")),
        // Contesta el segundo destino: no hay nada que recuperar.
        (Scenario::Forwarded, None),
        (Scenario::Voicemail, Some("callback")),
        (Scenario::Failed, Some("callback")),
        (Scenario::PhoneSystem, Some("review")),
    ] {
        let path = simulate(&app, scenario).await;
        let (status, task) = get(&app, &cookie, &path).await;
        match kind {
            None => assert_eq!(status, StatusCode::NOT_FOUND, "{scenario:?}"),
            Some(kind) => {
                assert_eq!(task["kind"], kind, "{scenario:?}");
            }
        }
    }
    // Cinco llamadas sin contacto, pero nadie aparece dos veces con la misma tarea pendiente.
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    let tasks = list["tasks"].as_array().unwrap();
    let total: i64 = tasks
        .iter()
        .map(|task| task["calls"].as_i64().unwrap())
        .sum();
    assert_eq!(total, 5);
    let mut people: Vec<_> = tasks
        .iter()
        .map(|task| (task["kind"].as_str(), task["contact"].as_str()))
        .collect();
    people.sort_unstable();
    people.dedup();
    assert_eq!(people.len(), tasks.len());
}

#[sqlx::test]
async fn el_ejemplo_del_encargo_da_cuatro_y_siete_minutos(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let path = simulate(&app, Scenario::NoAnswer).await;
    assert_eq!(
        act(&app, &cookie, &path, json!({ "action": "claim" }))
            .await
            .0,
        StatusCode::OK
    );

    advance(&app, 4 * 60).await;
    let attempt = |result| json!({ "action": "attempt", "result": result });
    let (status, task) = act(&app, &cookie, &path, attempt("no_answer")).await;
    assert_eq!(status, StatusCode::OK);
    // Un intento sin éxito no cierra la tarea ni cuenta como contacto.
    assert_eq!(task["status"], "open");
    assert_eq!(task["seconds_to_first_attempt"], 4 * 60);
    assert!(task["seconds_to_contact"].is_null());

    advance(&app, 3 * 60).await;
    let (_, task) = act(&app, &cookie, &path, attempt("contacted")).await;
    assert_eq!(task["seconds_to_first_attempt"], 4 * 60);
    assert_eq!(task["seconds_to_contact"], 7 * 60);

    let book = json!({ "action": "book", "at": "2026-12-17T16:00:00Z" });
    let (_, task) = act(&app, &cookie, &path, book.clone()).await;
    assert_eq!(task["status"], "booked");
    assert_eq!(task["appointment_at"], "2026-12-17T16:00:00Z");
    assert_eq!(
        actions(&task),
        ["opened", "claim", "attempt", "attempt", "book"]
    );
    assert_eq!(task["history"][1]["person"], "Lucía Ferrer");
    assert_eq!(
        act(&app, &cookie, &path, book).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(get(&app, &cookie, "/api/tasks").await.1["tasks"], json!([]));
}

#[sqlx::test]
async fn si_dos_la_toman_a_la_vez_solo_una_lo_consigue(pool: PgPool) {
    let app = demo(&pool).await;
    let (lucia, marcos) = (login(&app, "lucia").await, login(&app, "marcos").await);
    for _ in 0..10 {
        let path = simulate(&app, Scenario::Busy).await;
        let claim = || json!({ "action": "claim" });
        let (first, second) = tokio::join!(
            act(&app, &lucia, &path, claim()),
            act(&app, &marcos, &path, claim())
        );
        let mut statuses = [first.0, second.0];
        statuses.sort();
        assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
        let (_, task) = get(&app, &lucia, &path).await;
        assert_eq!(actions(&task), ["opened", "claim"]);
        assert_eq!(task["mine"], first.0 == StatusCode::OK);
        // Se cierra para que la siguiente llamada de esa persona abra otra.
        let owner = if first.0 == StatusCode::OK {
            &lucia
        } else {
            &marcos
        };
        let dismiss = json!({ "action": "dismiss", "reason": "Prueba" });
        assert_eq!(act(&app, owner, &path, dismiss).await.0, StatusCode::OK);
    }
}

#[sqlx::test]
async fn la_ultima_llamada_va_arriba_aunque_haya_vencidas(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let first = simulate(&app, Scenario::Voicemail).await;
    let second = simulate(&app, Scenario::NoAnswer).await;
    advance(&app, 16 * 60).await;
    let last = simulate(&app, Scenario::Busy).await;

    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    let order: Vec<_> = list["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| format!("/api/tasks/{}", task["call_id"].as_str().unwrap()))
        .collect();
    assert_eq!(order, [last.clone(), second, first.clone()]);
    // El aviso de vencida se sigue viendo.
    assert_eq!(list["tasks"][0]["reasons"], json!([]));
    assert_eq!(
        list["tasks"][2]["reasons"],
        json!(["overdue", "left_message"])
    );
}

#[sqlx::test]
async fn una_prueba_tardia_cierra_la_tarea_sin_borrar_el_trabajo(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let call = CallRef {
        id: Uuid::from_u128(77),
        organization_id: Uuid::from_u128(1 << 64),
        location_id: Uuid::from_u128((1 << 64) + 1),
        contact_id: None,
    };
    let mut tx = pool.begin().await.unwrap();
    // Dos veces cada evento: sigue habiendo una sola tarea.
    for event in Scenario::PhoneSystem
        .events(clock::start())
        .iter()
        .flat_map(|event| [event, event])
    {
        record(&mut tx, &call, event).await.unwrap();
    }
    tx.commit().await.unwrap();
    let path = format!("/api/tasks/{}", call.id);
    act(&app, &cookie, &path, json!({ "action": "claim" })).await;
    let attempt =
        json!({ "action": "attempt", "result": "no_answer", "note": "Vuelvo a probar luego" });
    act(&app, &cookie, &path, attempt).await;

    let mut tx = pool.begin().await.unwrap();
    let late = Event {
        key: "late".into(),
        sequence: 9,
        at: clock::start() + chrono::TimeDelta::minutes(20),
        kind: EventKind::HumanConfirmed { leg: 1 },
    };
    record(&mut tx, &call, &late).await.unwrap();
    tx.commit().await.unwrap();
    let (_, task) = get(&app, &cookie, &path).await;
    assert_eq!(task["status"], "answered");
    assert_eq!(task["assignee"], "Lucía Ferrer");
    assert_eq!(actions(&task), ["opened", "claim", "attempt", "answered"]);
    assert_eq!(
        task["history"][2]["change"]["note"],
        "Vuelvo a probar luego"
    );

    // Si alguien corrige el resultado, la tarea vuelve con todo su historial.
    let correction = json!({ "outcome": "missed", "reason": "Era el contestador" });
    let corrections = format!("/api/calls/{}/corrections", call.id);
    assert_eq!(
        post(&app, &cookie, &corrections, correction).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, task) = get(&app, &cookie, &path).await;
    assert_eq!(
        (&task["status"], &task["kind"]),
        (&json!("open"), &json!("callback"))
    );
    assert_eq!(actions(&task).last(), Some(&"reopened"));
}

#[sqlx::test]
async fn nadie_de_fuera_ve_ni_toca_las_tareas(pool: PgPool) {
    let app = demo(&pool).await;
    let path = simulate(&app, Scenario::NoAnswer).await;
    for (name, expected) in [
        ("tomas", StatusCode::NOT_FOUND),
        ("jordan", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::FORBIDDEN),
        ("alex", StatusCode::FORBIDDEN),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(get(&app, &cookie, &path).await.0, expected, "{name}");
        assert_eq!(
            act(&app, &cookie, &path, json!({ "action": "claim" }))
                .await
                .0,
            expected,
            "{name}"
        );
        if expected == StatusCode::NOT_FOUND {
            assert_eq!(
                get(&app, &cookie, "/api/tasks").await.1["tasks"],
                json!([]),
                "{name}"
            );
        }
    }
    let rewritten = sqlx::query("UPDATE task_events SET at = now()")
        .execute(&pool)
        .await;
    assert!(rewritten.is_err());
}

#[sqlx::test]
async fn direccion_puede_soltar_la_tarea_y_nadie_mas_la_cierra_por_detras(pool: PgPool) {
    let app = demo(&pool).await;
    let task = simulate(&app, Scenario::NoAnswer).await;
    let (lucia, marcos, elena) = (
        login(&app, "lucia").await,
        login(&app, "marcos").await,
        login(&app, "elena").await,
    );
    assert_eq!(get(&app, &elena, &task).await.1["can_release"], false);
    act(&app, &marcos, &task, json!({ "action": "claim" })).await;
    for (cookie, expected) in [(&marcos, true), (&elena, true), (&lucia, false)] {
        assert_eq!(get(&app, cookie, &task).await.1["can_release"], expected);
    }

    // Corregir la llamada cerraría la tarea que tiene otra persona.
    let correction = format!("{}/corrections", task.replace("/tasks/", "/calls/"));
    let body = json!({ "outcome": "answered", "reason": "Hablé con ella" });
    let (status, _) = post(&app, &lucia, &correction, body.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = post(&app, &marcos, &correction, body).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn la_ficha_trae_las_demas_llamadas_de_esa_persona_y_de_nadie_mas(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let mut paths = Vec::new();
    for scenario in [Scenario::Answered, Scenario::Busy, Scenario::NoAnswer] {
        paths.push(simulate(&app, scenario).await);
        advance(&app, 60).await;
    }
    // Las tres llamadas pasan a ser de la misma persona, y una cuarta es de otra.
    let ids: Vec<Uuid> = paths
        .iter()
        .map(|path| path.rsplit('/').next().unwrap().parse().unwrap())
        .collect();
    let stranger = simulate(&app, Scenario::Busy).await;
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c.id FROM contacts c JOIN calls k USING (location_id) WHERE k.id = $1 ORDER BY c.id LIMIT 2",
    )
    .bind(ids[0])
    .fetch_all(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE calls SET contact_id = CASE WHEN id = ANY($1) THEN $2 ELSE $3 END")
        .bind(&ids)
        .bind(people[0])
        .bind(people[1])
        .execute(&pool)
        .await
        .unwrap();

    let (_, task) = get(&app, &cookie, &paths[2]).await;
    let others: Vec<_> = task["other_calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(others, ["busy", "answered"]);
    let (_, task) = get(&app, &cookie, &stranger).await;
    assert_eq!(task["other_calls"], json!([]));
}

/// Una llamada de alguien a Jacaranda que acaba como diga el guion.
async fn call_from(pool: &PgPool, id: u128, contact: Option<Uuid>, minute: i64, how: Scenario) {
    let call = CallRef {
        id: Uuid::from_u128(id),
        organization_id: Uuid::from_u128(1 << 64),
        location_id: Uuid::from_u128((1 << 64) + 1),
        contact_id: contact,
    };
    let start = clock::start() + chrono::TimeDelta::minutes(minute);
    let mut tx = pool.begin().await.unwrap();
    for event in how.events(start) {
        record(&mut tx, &call, &event).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn someone(pool: &PgPool) -> Option<Uuid> {
    sqlx::query_scalar("SELECT id FROM contacts WHERE location_id = $1 ORDER BY id LIMIT 1")
        .bind(Uuid::from_u128((1 << 64) + 1))
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn open_tasks(app: &Router, cookie: &str) -> Vec<Value> {
    let (_, list) = get(app, cookie, "/api/tasks").await;
    list["tasks"].as_array().unwrap().clone()
}

#[sqlx::test]
async fn si_vuelve_a_llamar_se_suma_a_su_tarea_y_la_conserva_quien_la_tenia(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let person = someone(&pool).await;
    call_from(&pool, 1, person, 0, Scenario::NoAnswer).await;
    let path = format!("/api/tasks/{}", Uuid::from_u128(1));
    act(&app, &cookie, &path, json!({ "action": "claim" })).await;
    // Había quedado para mañana, pero vuelve a llamar.
    let later = json!({ "action": "follow_up", "at": "2026-12-17T16:00:00Z" });
    act(&app, &cookie, &path, later).await;
    call_from(&pool, 2, person, 10, Scenario::Voicemail).await;

    let tasks = open_tasks(&app, &cookie).await;
    assert_eq!(tasks.len(), 1);
    let task = &tasks[0];
    assert_eq!(task["call_id"], json!(Uuid::from_u128(1)));
    assert_eq!((&task["calls"], &task["mine"]), (&json!(2), &json!(true)));
    assert_eq!(task["reasons"], json!(["left_message", "called_again"]));
    assert!(task["due_at"].as_str().unwrap() < "2026-12-16T16:00:00Z");
    assert!(task["last_call_at"].as_str() > task["opened_at"].as_str());

    // Una sola cita cierra las dos llamadas.
    let book = json!({ "action": "book", "at": "2026-12-17T16:00:00Z" });
    assert_eq!(act(&app, &cookie, &path, book).await.0, StatusCode::OK);
    assert!(open_tasks(&app, &cookie).await.is_empty());
    let booked: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE status = 'booked'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(booked, 1);

    // Ya resuelta, otra llamada perdida es trabajo nuevo.
    call_from(&pool, 3, person, 60, Scenario::NoAnswer).await;
    let tasks = open_tasks(&app, &cookie).await;
    assert_eq!((tasks.len(), &tasks[0]["calls"]), (1, &json!(1)));
}

#[sqlx::test]
async fn si_una_de_las_llamadas_si_se_contesto_la_otra_sigue_pendiente(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let person = someone(&pool).await;
    call_from(&pool, 1, person, 0, Scenario::NoAnswer).await;
    call_from(&pool, 2, person, 5, Scenario::NoAnswer).await;
    let path = |id| format!("/api/tasks/{}", Uuid::from_u128(id));
    act(&app, &cookie, &path(1), json!({ "action": "claim" })).await;
    let attempt = json!({ "action": "attempt", "result": "no_answer" });
    act(&app, &cookie, &path(1), attempt).await;

    let correct = async |id, outcome| {
        let path = format!("/api/calls/{}/corrections", Uuid::from_u128(id));
        let body = json!({ "outcome": outcome, "reason": "Lo comprobé" });
        assert_eq!(
            post(&app, &cookie, &path, body).await.0,
            StatusCode::NO_CONTENT
        );
    };
    correct(1, "answered").await;
    let tasks = open_tasks(&app, &cookie).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["call_id"], json!(Uuid::from_u128(2)));
    assert_eq!(
        (&tasks[0]["calls"], &tasks[0]["mine"]),
        (&json!(1), &json!(true))
    );
    // El trabajo hecho con la primera se sigue viendo.
    let (_, task) = get(&app, &cookie, &path(2)).await;
    let mut seen = actions(&task);
    seen.sort_unstable();
    assert_eq!(seen, ["attempt", "claim", "opened"]);

    // Si al final tampoco se contestó, se suma a la que quedó abierta.
    correct(1, "missed").await;
    let tasks = open_tasks(&app, &cookie).await;
    assert_eq!((tasks.len(), &tasks[0]["calls"]), (1, &json!(2)));
    correct(1, "answered").await;
    correct(2, "answered").await;
    assert!(open_tasks(&app, &cookie).await.is_empty());
}

#[sqlx::test]
async fn solo_se_juntan_las_llamadas_de_la_misma_persona(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    // Sin contacto ni teléfono no se sabe si es la misma persona.
    call_from(&pool, 1, None, 0, Scenario::NoAnswer).await;
    call_from(&pool, 2, None, 5, Scenario::NoAnswer).await;
    call_from(&pool, 3, someone(&pool).await, 6, Scenario::NoAnswer).await;
    // Comprobar si hablaron es otro trabajo.
    call_from(&pool, 4, someone(&pool).await, 7, Scenario::PhoneSystem).await;
    assert_eq!(open_tasks(&app, &cookie).await.len(), 4);
}

#[sqlx::test]
async fn dos_llamadas_a_la_vez_no_abren_dos_tareas(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let person = someone(&pool).await;
    tokio::join!(
        call_from(&pool, 1, person, 0, Scenario::NoAnswer),
        call_from(&pool, 2, person, 0, Scenario::NoAnswer),
        call_from(&pool, 3, person, 0, Scenario::Busy),
    );
    let tasks = open_tasks(&app, &cookie).await;
    assert_eq!((tasks.len(), &tasks[0]["calls"]), (1, &json!(3)));
}
