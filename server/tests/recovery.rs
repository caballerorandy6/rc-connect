//! Recuperar el acceso con una contraseña temporal que llega por correo.

mod common;

use axum::http::StatusCode;
use common::{demo, get, login, send, try_login};
use rc_connect::seed;
use serde_json::json;
use sqlx::PgPool;

const LUCIA: &str = "lucia@demo.example";

async fn ask(app: &axum::Router, email: &str) -> StatusCode {
    let body = json!({ "email": email });
    send(app, "", "POST", "/api/password/forgot", Some(body))
        .await
        .0
}

async fn letters(pool: &PgPool) -> Vec<(String, String)> {
    sqlx::query_as("SELECT recipient, body FROM emails ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn quien_olvida_su_contraseña_entra_con_una_temporal_y_pone_otra(pool: PgPool) {
    let app = demo(&pool).await;
    // Las cuentas de la demo no reciben nada, ni las que no existen. La respuesta es la misma.
    for email in [LUCIA, "nadie@clinica.example"] {
        assert_eq!(ask(&app, email).await, StatusCode::NO_CONTENT);
    }
    assert!(letters(&pool).await.is_empty());

    sqlx::query("UPDATE users SET is_demo = false WHERE email = $1")
        .bind(LUCIA)
        .execute(&pool)
        .await
        .unwrap();
    // Pedirla dos veces seguidas no manda dos correos.
    for _ in 0..2 {
        assert_eq!(
            ask(&app, " Lucia@demo.example ").await,
            StatusCode::NO_CONTENT
        );
    }
    let sent = letters(&pool).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, LUCIA);
    let temporary = sent[0]
        .1
        .lines()
        .find_map(|line| line.strip_prefix("Contraseña temporal: "))
        .unwrap()
        .to_owned();

    // La de siempre sigue valiendo: pedirla en nombre de otro no le quita nada.
    login(&app, "lucia").await;
    let (status, cookie, _) = try_login(&app, LUCIA, &temporary).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cookie = cookie.unwrap().split(';').next().unwrap().to_owned();
    // Con la temporal no se sigue hasta poner una nueva.
    assert_eq!(
        get(&app, &cookie, "/api/me").await.1["must_change_password"],
        true
    );
    assert_eq!(
        get(&app, &cookie, "/api/tasks").await.0,
        StatusCode::FORBIDDEN
    );
    let new = json!({ "current": temporary, "new": "una contraseña nueva y larga" });
    let (status, ..) = send(&app, &cookie, "POST", "/api/password", Some(new)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(get(&app, &cookie, "/api/tasks").await.0, StatusCode::OK);

    // Ni la temporal ni la antigua valen ya.
    for old in [temporary.as_str(), seed::PASSWORD] {
        assert_eq!(
            try_login(&app, LUCIA, old).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    let (status, ..) = try_login(&app, LUCIA, "una contraseña nueva y larga").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn la_temporal_caduca_a_la_media_hora(pool: PgPool) {
    let app = demo(&pool).await;
    sqlx::query("UPDATE users SET is_demo = false WHERE email = $1")
        .bind(LUCIA)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(ask(&app, LUCIA).await, StatusCode::NO_CONTENT);
    let body = letters(&pool).await.remove(0).1;
    let temporary = body
        .lines()
        .find_map(|line| line.strip_prefix("Contraseña temporal: "))
        .unwrap();
    sqlx::query("UPDATE users SET recovery_expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        try_login(&app, LUCIA, temporary).await.0,
        StatusCode::UNAUTHORIZED
    );
}
