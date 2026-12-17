//! El horario de cada clínica: quién lo cambia, qué recibe la centralita y cuándo vence una tarea.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, send};
use rc_connect::voice::{catch_up, write_hours};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn clinics(app: &Router, cookie: &str) -> Vec<Value> {
    let (status, list) = get(app, cookie, "/api/clinics").await;
    assert_eq!(status, StatusCode::OK);
    list.as_array().unwrap().clone()
}

async fn set(app: &Router, cookie: &str, id: &Value, body: Value) -> StatusCode {
    let path = format!("/api/clinics/{}", id.as_str().unwrap());
    send(app, cookie, "PUT", &path, Some(body)).await.0
}

fn weekday(day: u8, opens: &str, closes: &str) -> Value {
    json!({ "weekday": day, "opens": opens, "closes": closes })
}

async fn jacaranda(pool: &PgPool) -> Value {
    let id: uuid::Uuid =
        sqlx::query_scalar("SELECT location_id FROM phone_lines WHERE number = '8001'")
            .fetch_one(pool)
            .await
            .unwrap();
    json!(id)
}

#[sqlx::test]
async fn cada_persona_solo_cambia_las_clinicas_que_dirige(pool: PgPool) {
    let app = demo(&pool).await;
    let closed = json!({ "days": [], "closed_days": [], "menu": false, "record": false });
    let all: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM locations")
        .fetch_all(&pool)
        .await
        .unwrap();
    let people: Vec<(String, bool)> = sqlx::query_as(
        "SELECT split_part(u.email, '@', 1),
                coalesce(bool_or(m.role IN ('owner', 'supervisor')), false)
         FROM users u LEFT JOIN memberships m ON m.user_id = u.id GROUP BY u.id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(people.iter().any(|(_, manages)| *manages));
    for (name, manages) in people {
        let cookie = login(&app, &name).await;
        let (status, list) = get(&app, &cookie, "/api/clinics").await;
        let expected = if manages {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(status, expected, "{name}");
        let own: Vec<String> = list
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|clinic| clinic["id"].as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default();
        for id in &all {
            let expected = if !manages {
                StatusCode::FORBIDDEN
            } else if own.contains(&id.to_string()) {
                StatusCode::NO_CONTENT
            } else {
                StatusCode::NOT_FOUND
            };
            assert_eq!(
                set(&app, &cookie, &json!(id), closed.clone()).await,
                expected,
                "{name}"
            );
        }
    }
    assert_eq!(
        get(&app, "", "/api/clinics").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn guarda_el_horario_y_rechaza_el_que_no_tiene_sentido(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "elena").await;
    let clinic = clinics(&app, &cookie).await.remove(0);
    // La demo empieza un miércoles a las 9, con la clínica abierta.
    assert_eq!(
        (&clinic["open_now"], &clinic["opens_at"]),
        (&json!(true), &json!(null))
    );
    assert_eq!(clinic["days"].as_array().unwrap().len(), 6);

    let bad = [
        json!([weekday(1, "18:00:00", "08:00:00")]),
        json!([weekday(1, "08:00:00", "08:00:00")]),
        json!([weekday(8, "08:00:00", "18:00:00")]),
        json!([
            weekday(2, "08:00:00", "12:00:00"),
            weekday(2, "13:00:00", "18:00:00")
        ]),
    ];
    for days in bad {
        let body = json!({ "days": days, "closed_days": [], "menu": false, "record": false });
        assert_eq!(
            set(&app, &cookie, &clinic["id"], body).await,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(clinics(&app, &cookie).await[0], clinic);

    let body = json!({
        "days": [weekday(3, "08:00:00", "18:00:00"), weekday(4, "10:30:00", "18:00:00")],
        "closed_days": ["2026-12-16"],
        "menu": true, "record": false,
    });
    assert_eq!(
        set(&app, &cookie, &clinic["id"], body).await,
        StatusCode::NO_CONTENT
    );
    let clinic = clinics(&app, &cookie).await.remove(0);
    assert_eq!(
        (&clinic["open_now"], &clinic["menu"]),
        (&json!(false), &json!(true))
    );
    // Mañana, jueves, a las 10:30 de Houston.
    assert_eq!(clinic["opens_at"], "2026-12-17T16:30:00Z");
}

#[sqlx::test]
async fn la_centralita_recibe_el_horario_de_cada_numero(pool: PgPool) {
    let app = demo(&pool).await;
    let dir = std::env::temp_dir().join(format!("rc-connect-horarios-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = || std::fs::read_to_string(dir.join("8001")).unwrap();

    write_hours(&pool, &dir).await.unwrap();
    assert_eq!(file(), "menu 0\ngrabar 0\n0 99999999999\n");
    let cookie = login(&app, "elena").await;
    let body = json!({ "days": [weekday(1, "08:00:00", "09:00:00")], "closed_days": [], "menu": true, "record": false });
    set(&app, &cookie, &jacaranda(&pool).await, body).await;
    write_hours(&pool, &dir).await.unwrap();
    // El reloj de la demo está en miércoles: cerrada hasta que alguien lo mueva.
    assert_eq!(file(), "menu 1\ngrabar 0\n");

    // Con el reloj de verdad van los ratos en que abre, para que siga valiendo con la aplicación apagada.
    sqlx::query("DELETE FROM demo_clock")
        .execute(&pool)
        .await
        .unwrap();
    write_hours(&pool, &dir).await.unwrap();
    let text = file();
    let spans: Vec<(i64, i64)> = text
        .lines()
        .skip(2)
        .map(|line| {
            let (opens, closes) = line.split_once(' ').unwrap();
            (opens.parse().unwrap(), closes.parse().unwrap())
        })
        .collect();
    assert!((8..=9).contains(&spans.len()), "{text}");
    assert!(spans.iter().all(|(opens, closes)| closes - opens == 3600));
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn quien_llama_con_la_clinica_cerrada_se_devuelve_al_abrir(pool: PgPool) {
    let app = demo(&pool).await;
    // Las 22:00 de Houston.
    post(
        &app,
        "",
        "/api/demo/clock/advance",
        json!({ "seconds": 13 * 3600 }),
    )
    .await;
    let log = std::env::temp_dir().join(format!("rc-connect-cerrada-{}.csv", std::process::id()));
    let line = |second: u32, step: &str| {
        format!(
            "{}.0|{{\"extra\":\"{step}|0|9.1|8001|+17135550100\"}}\n",
            1_797_440_500 + second
        )
    };
    let text = line(0, "started") + &line(0, "closed") + &line(1, "menu-2") + &line(9, "ended");
    std::fs::write(&log, text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    std::fs::remove_file(&log).unwrap();

    let cookie = login(&app, "lucia").await;
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    let task = &list["tasks"][0];
    assert_eq!(
        (&task["outcome"], &task["topic"]),
        (&json!("missed"), &json!("billing"))
    );
    assert_eq!(task["reasons"], json!(["after_hours"]));
    // El plazo cuenta desde las 8 del jueves, no desde las 22 del miércoles.
    let due = task["due_at"].as_str().unwrap();
    assert!(due.starts_with("2026-12-17T14:"), "{due}");
}
