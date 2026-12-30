use std::path::Path;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use rc_connect::{routes, seed};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

fn demo_app(pool: PgPool) -> Router {
    routes::app(pool, true, None, None, Path::new("no-existe"))
}

async fn call(app: &Router, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test]
async fn carga_dos_empresas_con_sus_sedes(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    let (status, body) = call(&demo_app(pool), "GET", "/api/demo/overview", None).await;
    assert_eq!(status, StatusCode::OK);
    let sizes: Vec<_> = body["organizations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|organization| organization["locations"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, [17, 2]);
}

#[sqlx::test]
async fn reiniciar_devuelve_siempre_el_mismo_estado(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    let app = demo_app(pool.clone());
    let (_, initial) = call(&app, "GET", "/api/demo/overview", None).await;

    let (status, clock) = call(
        &app,
        "POST",
        "/api/demo/clock/advance",
        Some(json!({ "seconds": 120 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(clock["now"], "2026-12-16T15:02:00Z");
    sqlx::query("DELETE FROM locations")
        .execute(&pool)
        .await
        .unwrap();
    // Volver a arrancar no pisa los cambios.
    seed::ensure_seeded(&pool).await.unwrap();
    let (_, changed) = call(&app, "GET", "/api/demo/overview", None).await;
    assert_ne!(changed, initial);

    let (status, _) = call(&app, "POST", "/api/demo/reset", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, restored) = call(&app, "GET", "/api/demo/overview", None).await;
    assert_eq!(restored, initial);
}

#[sqlx::test]
async fn rechaza_un_avance_no_valido(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    let (status, _) = call(
        &demo_app(pool),
        "POST",
        "/api/demo/clock/advance",
        Some(json!({ "seconds": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test]
async fn no_reinicia_si_hay_una_empresa_real(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    sqlx::query("UPDATE organizations SET is_demo = false WHERE name = 'Demo Auto Repair'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(seed::reset(&pool).await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM locations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 19);
}

#[sqlx::test]
async fn sin_modo_demo_no_existen_los_controles(pool: PgPool) {
    let app = routes::app(pool, false, None, None, Path::new("no-existe"));
    for (method, path) in [
        ("GET", "/api/demo/overview"),
        ("POST", "/api/demo/clock/advance"),
        ("POST", "/api/demo/reset"),
    ] {
        assert_eq!(
            call(&app, method, path, None).await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    assert_eq!(
        call(&app, "GET", "/api/health", None).await.0,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn envia_las_cabeceras_de_seguridad(pool: PgPool) {
    let request = Request::get("/api/health").body(Body::empty()).unwrap();
    let response = demo_app(pool).oneshot(request).await.unwrap();
    for name in [
        "content-security-policy",
        "x-content-type-options",
        "x-frame-options",
    ] {
        assert!(response.headers().contains_key(name), "falta {name}");
    }
}

#[sqlx::test]
async fn la_pagina_solo_puede_avisar_de_errores_a_la_direccion_configurada(pool: PgPool) {
    let dsn = "https://publica@o1.ingest.sentry.io/2".parse().unwrap();
    for (dsn, expected) in [(None, false), (Some(dsn), true)] {
        let app = routes::app(pool.clone(), true, None, dsn, Path::new("no-existe"));
        let request = Request::get("/api/health").body(Body::empty()).unwrap();
        let response = app.oneshot(request).await.unwrap();
        let policy = response.headers()["content-security-policy"]
            .to_str()
            .unwrap();
        assert_eq!(
            policy.contains("https://o1.ingest.sentry.io"),
            expected,
            "{policy}"
        );
    }
}

#[sqlx::test]
async fn cada_respuesta_dice_la_version_de_la_pagina_y_la_pagina_no_se_guarda(pool: PgPool) {
    let dir = std::env::temp_dir().join(format!("rc-connect-{}-version", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "<!doctype html>").unwrap();
    std::fs::write(dir.join("version.txt"), "abc123\n").unwrap();
    let get = async |app: &Router, path: &str| {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        app.clone().oneshot(request).await.unwrap()
    };

    let app = routes::app(pool.clone(), true, None, None, &dir);
    let health = get(&app, "/api/health").await;
    assert_eq!(health.headers()["x-app-version"], "abc123");
    assert_eq!(health.headers()["cache-control"], "no-store");
    // Cualquier dirección de la aplicación devuelve la página, y siempre se vuelve a pedir.
    for path in ["/", "/llamadas"] {
        let page = get(&app, path).await;
        assert_eq!(page.status(), StatusCode::OK, "{path}");
        assert_eq!(page.headers()["cache-control"], "no-cache", "{path}");
    }

    // Sin página compilada no hay versión que anunciar.
    let health = get(&demo_app(pool), "/api/health").await;
    assert!(!health.headers().contains_key("x-app-version"));
    std::fs::remove_dir_all(dir).unwrap();
}
