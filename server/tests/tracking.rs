//! Números por origen: qué número ve cada visitante, de dónde viene cada llamada y qué sabe Google Ads.

mod common;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use common::{demo, get, login, post};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const ADS: &str = "+19365550101";
const PROFILE: &str = "+14095550101";
const POOL: [&str; 4] = [
    "+12545550101",
    "+14305550101",
    "+19035550101",
    "+19795550101",
];

/// Como la envía la web de la clínica: texto, sin sesión y desde otra página.
async fn visit(app: &Router, body: Value) -> (StatusCode, Option<String>, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/public/visits")
        .header(header::CONTENT_TYPE, "text/plain")
        .header(header::ORIGIN, "https://clinica.example")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let origin = response
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 100_000).await.unwrap();
    (
        status,
        origin,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn number_for(app: &Router, body: Value) -> String {
    let (status, origin, assigned) = visit(app, body).await;
    assert_eq!((status, origin.as_deref()), (StatusCode::OK, Some("*")));
    assigned["number"].as_str().unwrap().to_owned()
}

async fn call(app: &Router, number: &str) -> Value {
    let body = json!({ "scenario": "answered", "number": number });
    let (status, call) = post(app, "", "/api/demo/calls", body).await;
    assert_eq!(status, StatusCode::OK);
    call
}

fn row<'a>(list: &'a Value, number: &str) -> &'a Value {
    list["numbers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["number"] == number)
        .unwrap()
}

#[sqlx::test]
async fn cada_visitante_ve_el_numero_de_su_origen(pool: PgPool) {
    let app = demo(&pool).await;
    let site = "clinica-1";
    assert_eq!(
        number_for(&app, json!({ "site": site, "gclid": "clic-1" })).await,
        ADS
    );
    assert_eq!(
        number_for(&app, json!({ "site": site, "utm_source": "gmb" })).await,
        PROFILE
    );
    // Los de la web se reparten: no se repite ninguno hasta haberlos enseñado todos.
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push(number_for(&app, json!({ "site": site })).await);
    }
    assert_eq!(seen[..4], POOL);
    assert_eq!(seen[4], POOL[0]);
    // Otra clínica tiene los suyos.
    assert_eq!(
        number_for(&app, json!({ "site": "clinica-2", "gclid": "clic-2" })).await,
        "+19365550102"
    );

    for (body, expected) in [
        (json!({ "site": "no-existe" }), StatusCode::NOT_FOUND),
        (json!({ "site": "" }), StatusCode::NOT_FOUND),
        (
            json!({ "site": site, "gclid": "x".repeat(201) }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (json!("hola"), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        assert_eq!(visit(&app, body.clone()).await.0, expected, "{body}");
    }
    // De la visita no queda nada que identifique a nadie.
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns
         WHERE table_name = 'web_visits' ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        columns,
        ["ad_campaign", "at", "gclid", "id", "number", "source"]
    );
}

#[sqlx::test]
async fn la_llamada_queda_con_su_origen_y_google_ads_se_entera(pool: PgPool) {
    let app = demo(&pool).await;
    let visitor = json!({ "site": "clinica-1", "gclid": "clic-1", "utm_campaign": "implantes" });
    assert_eq!(number_for(&app, visitor).await, ADS);
    // Quien no tenía campaña se queda con la del número; quien ya tenía una, la conserva.
    let before: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT name, campaign FROM contacts
         WHERE location_id = (SELECT location_id FROM tracking_numbers WHERE number = $1) ORDER BY id",
    )
    .bind(ADS)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut callers = Vec::new();
    for number in [ADS, POOL[0], PROFILE] {
        callers.push(
            call(&app, number).await["contact"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    assert_eq!(
        callers,
        before
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
    );
    let after: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT campaign FROM contacts
         WHERE location_id = (SELECT location_id FROM tracking_numbers WHERE number = $1) ORDER BY id",
    )
    .bind(ADS)
    .fetch_all(&pool)
    .await
    .unwrap();
    let dialed_campaign = ["Google Ads", "Página web", "Google Business Profile"];
    for (index, (_, campaign)) in before.iter().enumerate() {
        let expected = campaign.clone().unwrap_or(dialed_campaign[index].into());
        assert_eq!(after[index].as_deref(), Some(expected.as_str()));
    }

    let sources: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT s.number, s.source, s.ad_campaign, s.gclid FROM call_sources s
         JOIN calls k ON k.id = s.call_id ORDER BY k.started_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        sources,
        [
            (
                ADS.into(),
                "google_ads".into(),
                Some("implantes".into()),
                Some("clic-1".into())
            ),
            (POOL[0].into(), "website".into(), None, None),
            (PROFILE.into(), "google_profile".into(), None, None),
        ]
    );

    // Solo lo que trajo un anuncio se le cuenta a Google Ads, y sin decir quién llamó.
    let (_, sent) = get(&app, "", "/api/demo/conversions").await;
    assert_eq!(
        sent,
        json!([{
            "campaign": "Google Ads",
            "location": "Clínica Jacaranda",
            "has_click": true,
            "at": sent[0]["at"],
            "status": "sent",
        }])
    );

    let nadia = login(&app, "nadia").await;
    let (status, list) = get(&app, &nadia, "/api/numbers").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["sites"].as_array().unwrap().len(), 17);
    assert_eq!(list["sites"][0]["site_key"], "clinica-1");
    assert_eq!(list["numbers"].as_array().unwrap().len(), 17 * 6);
    let ads = row(&list, ADS);
    assert_eq!(
        (
            &ads["source"],
            &ads["campaign"],
            &ads["calls"],
            &ads["reported"],
            &ads["unreported"]
        ),
        (
            &json!("google_ads"),
            &json!("Google Ads"),
            &json!(1),
            &json!(1),
            &json!(0)
        )
    );
    assert_eq!(row(&list, POOL[0])["calls"], 1);
    assert_eq!(row(&list, POOL[1])["calls"], 0);
    assert_eq!(row(&list, POOL[1])["last_call_at"], Value::Null);
    // Nada de quien llamó.
    let text = list.to_string();
    assert!(!text.contains("5550100") && !text.contains(&callers[0]));
}

#[sqlx::test]
async fn un_aviso_que_google_no_acepta_queda_a_la_vista_y_sin_clic_tambien_se_avisa(pool: PgPool) {
    let app = demo(&pool).await;
    // Sin pasar por la web: Google la reconoce por quién llamó y cuándo.
    call(&app, ADS).await;
    number_for(
        &app,
        json!({ "site": "clinica-1", "gclid": "clic-caducado" }),
    )
    .await;
    call(&app, ADS).await;
    let (_, sent) = get(&app, "", "/api/demo/conversions").await;
    let told: Vec<_> = sent
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["has_click"].as_bool().unwrap(),
                row["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(told, [(true, "failed"), (false, "sent")]);
    let elena = login(&app, "elena").await;
    let (_, list) = get(&app, &elena, "/api/numbers").await;
    let ads = row(&list, ADS);
    assert_eq!(
        (&ads["calls"], &ads["reported"], &ads["unreported"]),
        (&json!(2), &json!(1), &json!(1))
    );
}

#[sqlx::test]
async fn una_visita_vieja_no_explica_la_llamada(pool: PgPool) {
    let app = demo(&pool).await;
    number_for(&app, json!({ "site": "clinica-1", "gclid": "clic-1" })).await;
    let step = json!({ "seconds": 3600 });
    for _ in 0..2 {
        assert_eq!(
            post(&app, "", "/api/demo/clock/advance", step.clone())
                .await
                .0,
            StatusCode::OK
        );
    }
    call(&app, ADS).await;
    let gclid: Option<String> = sqlx::query_scalar("SELECT gclid FROM call_sources")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(gclid, None);
}

#[sqlx::test]
async fn los_numeros_solo_los_ve_quien_ve_las_campanas_y_solo_los_suyos(pool: PgPool) {
    let app = demo(&pool).await;
    for (name, expected) in [
        ("elena", StatusCode::OK),
        ("nadia", StatusCode::OK),
        ("marcos", StatusCode::FORBIDDEN),
        ("lucia", StatusCode::FORBIDDEN),
        ("alex", StatusCode::FORBIDDEN),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(
            get(&app, &cookie, "/api/numbers").await.0,
            expected,
            "{name}"
        );
    }
    assert_eq!(
        get(&app, "", "/api/numbers").await.0,
        StatusCode::UNAUTHORIZED
    );
    // La otra empresa no tiene números: no ve los de la red de clínicas.
    let jordan = login(&app, "jordan").await;
    let (status, list) = get(&app, &jordan, "/api/numbers").await;
    if status == StatusCode::OK {
        assert_eq!(list, json!({ "sites": [], "numbers": [] }));
    }
    let unknown = json!({ "scenario": "answered", "number": "+19995550000" });
    assert_eq!(
        post(&app, "", "/api/demo/calls", unknown).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}
