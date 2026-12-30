//! Fax con un proveedor de verdad: aquí lo hace un servidor de mentira que contesta como FAXAGE.

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Router,
    body::{Body, to_bytes},
    extract::State,
    http::{Request, StatusCode, header},
    routing::post,
};
use common::{get, login};
use rc_connect::{
    audio::AudioKey,
    carriers::FaxCarrier,
    fax::{self, demo_pdf},
    faxage::Faxage,
    routes, seed,
};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

const CLINIC_FAX: &str = "8325550101";

/// Lo que el proveedor de mentira ha visto y lo que tiene que contestar.
#[derive(Default)]
struct Provider {
    asked: Vec<HashMap<String, String>>,
    /// Cómo va el envío 77.
    status: &'static str,
    /// Faxes que esperan: identificador, quién llama y a qué número.
    waiting: Vec<(&'static str, &'static str, &'static str)>,
    /// Si es falso, hace como que no se entera de que ya se recogieron.
    forgets: bool,
}

type Shared = Arc<Mutex<Provider>>;

async fn answer(
    State(provider): State<Shared>,
    Form(form): Form<HashMap<String, String>>,
) -> Vec<u8> {
    let mut provider = provider.lock().unwrap();
    provider.asked.push(form.clone());
    if form["username"] != "usuario" || form["company"] != "1234" || form["password"] != "clave" {
        return b"ERR02: Login incorrect".to_vec();
    }
    match form["operation"].as_str() {
        "sendfax" => b"JOBID: 77\n".to_vec(),
        "status" => format!(
            "77\t1\tFax\t7135550142\t{}\tTexto\t2026-12-24 10:00:00\t2026-12-24 10:01:00\t00:00:40\n",
            provider.status
        )
        .into_bytes(),
        "listfax" if provider.waiting.is_empty() => b"ERR11: No incoming faxes available".to_vec(),
        "listfax" => provider
            .waiting
            .iter()
            .map(|(id, from, to)| format!("{id}\t2026-12-24 09:00:00\t{from}\t{to}\n"))
            .collect::<String>()
            .into_bytes(),
        "getfax" => demo_pdf(&[&["Recibido por la red"]]),
        "handled" => {
            if !provider.forgets {
                let id = form["recvid"].clone();
                provider.waiting.retain(|(waiting, ..)| *waiting != id);
            }
            b"OK".to_vec()
        }
        _ => b"ERR08: Unknown operation specified or bad POST".to_vec(),
    }
}

/// La aplicación con una red de clínicas de verdad y el proveedor de mentira detrás.
async fn real(pool: &PgPool, with_provider: bool) -> (Router, Shared, Arc<Faxage>) {
    seed::ensure_seeded(pool).await.unwrap();
    sqlx::query("UPDATE organizations SET is_demo = false")
        .execute(pool)
        .await
        .unwrap();
    let provider = Shared::default();
    provider.lock().unwrap().status = "pending";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let fake = Router::new()
        .route("/", post(answer))
        .with_state(provider.clone());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    let faxage = Arc::new(Faxage::new(
        "usuario".into(),
        "1234".into(),
        "clave".into(),
        Some(url),
    ));
    let carrier = if with_provider {
        FaxCarrier::Faxage(faxage.clone())
    } else {
        FaxCarrier::Demo
    };
    let app = routes::app_with(
        pool.clone(),
        true,
        None,
        None,
        Path::new("no-existe"),
        carrier,
        rc_connect::carriers::SmsCarrier::Demo,
    );
    (app, provider, faxage)
}

async fn fax_out(app: &Router, cookie: &str, to: &str) -> (StatusCode, Value) {
    let (_, list) = get(app, cookie, "/api/faxes").await;
    let request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/clinics/{}/faxes?to={to}",
            list["clinics"][0]["id"].as_str().unwrap()
        ))
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/pdf")
        .body(Body::from(demo_pdf(&[&["Una hoja"]])))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn operations(provider: &Shared) -> Vec<String> {
    let provider = provider.lock().unwrap();
    provider
        .asked
        .iter()
        .map(|form| form["operation"].clone())
        .collect()
}

#[sqlx::test]
async fn un_envio_sale_por_el_proveedor_y_se_cierra_cuando_este_dice_como_acabo(pool: PgPool) {
    let (app, provider, faxage) = real(&pool, true).await;
    let lucia = login(&app, "lucia").await;
    let (status, sent) = fax_out(&app, &lucia, "7135550142").await;
    assert_eq!(status, StatusCode::OK);
    // Aceptado, pero aún no se sabe si llegó.
    assert_eq!(sent["status"], "sending");
    {
        let provider = provider.lock().unwrap();
        let form = &provider.asked[0];
        assert_eq!(form["operation"], "sendfax");
        assert_eq!(form["faxno"], "7135550142");
        // Quien lo recibe ve el número de fax de la clínica.
        assert_eq!(form["callerid"], CLINIC_FAX);
        assert_eq!(form["faxfilenames[]"], "fax.pdf");
        assert!(
            form["faxfiledata[]"].starts_with("JVBERi0"),
            "el PDF va en base64"
        );
    }

    let key = AudioKey::demo();
    fax::sync(&pool, &key, &faxage).await.unwrap();
    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    assert_eq!(list["faxes"][0]["status"], "sending");

    provider.lock().unwrap().status = "failure";
    fax::sync(&pool, &key, &faxage).await.unwrap();
    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    assert_eq!(list["faxes"][0]["status"], "failed");
    // Cerrado: no se vuelve a preguntar por él.
    let before = operations(&provider)
        .iter()
        .filter(|op| *op == "status")
        .count();
    fax::sync(&pool, &key, &faxage).await.unwrap();
    assert_eq!(
        operations(&provider)
            .iter()
            .filter(|op| *op == "status")
            .count(),
        before
    );
}

#[sqlx::test]
async fn lo_que_llega_al_numero_de_una_clinica_se_guarda_una_sola_vez(pool: PgPool) {
    let (app, provider, faxage) = real(&pool, true).await;
    let lucia = login(&app, "lucia").await;
    {
        let mut provider = provider.lock().unwrap();
        provider.waiting = vec![
            ("501", "7135550142", CLINIC_FAX),
            ("502", "7135550142", "2815550000"),
        ];
        // Como si el aviso de «recogido» se perdiera por el camino.
        provider.forgets = true;
    }
    let key = AudioKey::demo();
    fax::sync(&pool, &key, &faxage).await.unwrap();
    fax::sync(&pool, &key, &faxage).await.unwrap();

    let (_, list) = get(&app, &lucia, "/api/faxes").await;
    let faxes = list["faxes"].as_array().unwrap();
    assert_eq!(faxes.len(), 1, "ni repetido ni el de otro número");
    assert_eq!(
        (
            &faxes[0]["incoming"],
            &faxes[0]["number"],
            &faxes[0]["status"],
            &faxes[0]["pages"]
        ),
        (
            &Value::Bool(true),
            &Value::from("+17135550142"),
            &Value::from("received"),
            &Value::from(1)
        )
    );
    // El de un número que no es de ninguna clínica ni se descarga ni se marca.
    let provider = provider.lock().unwrap();
    let asked = |operation: &str, key: &str, value: &str| {
        provider
            .asked
            .iter()
            .filter(|form| {
                form["operation"] == operation && form.get(key).map(String::as_str) == Some(value)
            })
            .count()
    };
    assert_eq!(asked("getfax", "faxid", "501"), 1);
    assert_eq!(asked("handled", "recvid", "501"), 2);
    assert_eq!(asked("getfax", "faxid", "502"), 0);
    assert_eq!(asked("handled", "recvid", "502"), 0);
}

#[sqlx::test]
async fn lo_de_la_demo_no_llega_nunca_al_proveedor(pool: PgPool) {
    let (app, provider, _) = real(&pool, true).await;
    sqlx::query("UPDATE organizations SET is_demo = true")
        .execute(&pool)
        .await
        .unwrap();
    let lucia = login(&app, "lucia").await;
    let (_, sent) = fax_out(&app, &lucia, "7135550142").await;
    assert_eq!(sent["status"], "sent");
    assert_eq!(operations(&provider), Vec::<String>::new());
}

#[sqlx::test]
async fn sin_proveedor_un_fax_de_una_clinica_de_verdad_no_se_da_por_enviado(pool: PgPool) {
    let (app, provider, _) = real(&pool, false).await;
    let lucia = login(&app, "lucia").await;
    let (status, sent) = fax_out(&app, &lucia, "7135550142").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sent["status"], "failed");
    assert_eq!(operations(&provider), Vec::<String>::new());
}

#[sqlx::test]
async fn si_el_proveedor_rechaza_la_cuenta_el_envio_falla_y_no_se_queda_colgado(pool: PgPool) {
    let (_, _, _) = real(&pool, true).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let fake = Router::new()
        .route("/", post(answer))
        .with_state(Shared::default());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    let wrong = Arc::new(Faxage::new(
        "usuario".into(),
        "1234".into(),
        "otra".into(),
        Some(url),
    ));
    let app = routes::app_with(
        pool.clone(),
        true,
        None,
        None,
        Path::new("no-existe"),
        FaxCarrier::Faxage(wrong.clone()),
        rc_connect::carriers::SmsCarrier::Demo,
    );
    let lucia = login(&app, "lucia").await;
    let (_, sent) = fax_out(&app, &lucia, "7135550142").await;
    assert_eq!(sent["status"], "failed");
    let error = fax::sync(&pool, &AudioKey::demo(), &wrong)
        .await
        .unwrap_err();
    let text = format!("{error:#}");
    assert!(text.contains("ERR02"), "{text}");
    assert!(!text.contains("otra"), "{text}");
}
