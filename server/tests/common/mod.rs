//! Peticiones a la aplicación con la sesión de una persona de la demo.
#![allow(dead_code, reason = "cada archivo de pruebas usa solo una parte")]

use std::path::Path;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use rc_connect::{routes, seed};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

/// La demo sin la agenda de ejemplo de Clínica Jacaranda: cada prueba enciende la agenda donde la necesita.
pub async fn demo(pool: &PgPool) -> Router {
    let app = sample_demo(pool).await;
    sqlx::query("DELETE FROM appointments")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM location_modules WHERE module = 'appointments'")
        .execute(pool)
        .await
        .unwrap();
    app
}

/// La demo tal como la ve quien la abre.
pub async fn sample_demo(pool: &PgPool) -> Router {
    seed::ensure_seeded(pool).await.unwrap();
    routes::app(pool.clone(), true, None, None, Path::new("no-existe"))
}

pub async fn send(
    app: &Router,
    cookie: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Option<String>, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, set_cookie, body)
}

pub async fn try_login(
    app: &Router,
    email: &str,
    password: &str,
) -> (StatusCode, Option<String>, Value) {
    let body = json!({ "email": email, "password": password });
    send(app, "", "POST", "/api/login", Some(body)).await
}

pub async fn login(app: &Router, name: &str) -> String {
    let (status, cookie, _) = try_login(app, &format!("{name}@demo.example"), seed::PASSWORD).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    cookie.unwrap().split(';').next().unwrap().to_owned()
}

pub async fn get(app: &Router, cookie: &str, path: &str) -> (StatusCode, Value) {
    let (status, _, body) = send(app, cookie, "GET", path, None).await;
    (status, body)
}

pub async fn post(app: &Router, cookie: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let (status, _, body) = send(app, cookie, "POST", path, Some(body)).await;
    (status, body)
}
