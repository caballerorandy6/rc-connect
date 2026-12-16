//! Las llamadas con transacciones reales: repetidas, desordenadas, simultáneas y corregidas.

mod common;

use axum::http::StatusCode;
use common::{demo, get, login, post};
use rc_connect::{
    call_log::{CallRef, record},
    calls::{Event, Outcome},
    clock, seed,
    simulator::Scenario,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn call_at(location: u128) -> CallRef {
    CallRef {
        id: Uuid::from_u128(77),
        organization_id: Uuid::from_u128(1 << 64),
        location_id: Uuid::from_u128((1 << 64) + location),
        contact_id: Some(Uuid::from_u128((1 << 64) + (location << 16) + 1)),
    }
}

async fn save(pool: &PgPool, call: &CallRef, event: &Event) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    record(&mut tx, call, event).await?;
    Ok(tx.commit().await?)
}

async fn stored(pool: &PgPool) -> (i64, i64, Outcome, i16, bool) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM calls), (SELECT count(*) FROM call_events), outcome, legs,
                started_at = (SELECT now FROM demo_clock)
         FROM calls",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn repetidos_y_desordenados_dejan_una_sola_llamada(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    let mut events = Scenario::Forwarded.events(clock::start());
    events.reverse();
    for event in events.iter().chain(&events) {
        save(&pool, &call_at(1), event).await.unwrap();
    }
    assert_eq!(stored(&pool).await, (1, 6, Outcome::Answered, 2, true));
}

#[sqlx::test]
async fn los_eventos_simultaneos_no_se_pisan(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    let call = call_at(1);
    // Entra, suena, contesta una persona y termina.
    let events = Scenario::Answered.events(clock::start());
    for event in &events[..2] {
        save(&pool, &call, event).await.unwrap();
    }
    let mut first = pool.begin().await.unwrap();
    // El primero va a medias: tiene la llamada, pero aún no ha escrito nada en ella.
    sqlx::query("SELECT 1 FROM calls WHERE id = $1 FOR NO KEY UPDATE")
        .bind(call.id)
        .execute(&mut *first)
        .await
        .unwrap();
    let second = tokio::spawn({
        let (pool, call, end) = (pool.clone(), call.clone(), events[3].clone());
        async move { save(&pool, &call, &end).await }
    });
    // Tiempo de sobra para que el segundo calcule el resultado sin ver al primero, si pudiera.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(!second.is_finished());
    record(&mut first, &call, &events[2]).await.unwrap();
    first.commit().await.unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(stored(&pool).await, (1, 4, Outcome::Answered, 1, true));
}

#[sqlx::test]
async fn una_llamada_no_cambia_de_sede(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    let events = Scenario::Busy.events(clock::start());
    save(&pool, &call_at(1), &events[0]).await.unwrap();
    assert!(save(&pool, &call_at(2), &events[1]).await.is_err());
    assert_eq!(stored(&pool).await.1, 1);
}

#[sqlx::test]
async fn la_misma_simulacion_da_siempre_lo_mismo(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let mut runs: Vec<Vec<Value>> = Vec::new();
    for _ in 0..2 {
        seed::reset(&pool).await.unwrap();
        let mut run = Vec::new();
        for scenario in Scenario::ALL {
            let (status, simulated) =
                post(&app, "", "/api/demo/calls", json!({ "scenario": scenario })).await;
            assert_eq!(status, StatusCode::OK);
            let path = format!("/api/calls/{}", simulated["id"].as_str().unwrap());
            run.push(get(&app, &cookie, &path).await.1);
        }
        runs.push(run);
    }
    assert_eq!(runs[0], runs[1]);
    let outcomes: Vec<_> = runs[0]
        .iter()
        .map(|call| call["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(
        outcomes,
        [
            "answered",
            "busy",
            "missed",
            "answered",
            "voicemail",
            "failed",
            "unconfirmed"
        ]
    );
}

#[sqlx::test]
async fn corregir_conserva_lo_que_paso(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let (_, simulated) = post(
        &app,
        "",
        "/api/demo/calls",
        json!({ "scenario": "phone_system" }),
    )
    .await;
    let path = format!("/api/calls/{}", simulated["id"].as_str().unwrap());
    let corrections = format!("{path}/corrections");
    let before = get(&app, &cookie, &path).await.1;

    for body in [
        json!({ "outcome": "answered", "reason": "  " }),
        json!({ "outcome": "answered", "reason": "x".repeat(501) }),
        json!({ "outcome": "in_progress", "reason": "No ha terminado" }),
    ] {
        let (status, _) = post(&app, &cookie, &corrections, body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let body = json!({ "outcome": "answered", "reason": "Hablé con la persona" });
    assert_eq!(
        post(&app, &cookie, &corrections, body.clone()).await.0,
        StatusCode::NO_CONTENT
    );

    let after = get(&app, &cookie, &path).await.1;
    assert_eq!(after["outcome"], "answered");
    assert_eq!(after["original_outcome"], "unconfirmed");
    let (old, new) = (
        before["events"].as_array().unwrap(),
        after["events"].as_array().unwrap(),
    );
    assert_eq!(new[..old.len()], old[..]);
    assert_eq!(new[old.len()]["reason"], "Hablé con la persona");

    let rewritten = sqlx::query("UPDATE call_events SET sequence = 99")
        .execute(&pool)
        .await;
    assert!(rewritten.is_err());

    // Nadie de fuera de la sede puede verla ni corregirla.
    for (name, expected) in [
        ("tomas", StatusCode::NOT_FOUND),
        ("jordan", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::FORBIDDEN),
        ("alex", StatusCode::FORBIDDEN),
    ] {
        let other = login(&app, name).await;
        assert_eq!(get(&app, &other, &path).await.0, expected, "{name}");
        assert_eq!(
            post(&app, &other, &corrections, body.clone()).await.0,
            expected,
            "{name}"
        );
    }
}
