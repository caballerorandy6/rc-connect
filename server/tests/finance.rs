//! Dinero, importación y oferta con base de datos real.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, send};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// El ejemplo del encargo: 150 de gasto, un pago de 600 y una devolución de 60.
const EXAMPLE: &str = "\
id,tipo,fecha,sede,referencia,importe
r-1,reembolso,2026-12-12,Taller Centro,p-1,60
g-1,gasto,2026-12-01,Taller Centro,Google Ads,100
g-2,gasto,2026-12-01,Taller Norte,Google Ads,50.00
p-1,pago,2026-12-10,Taller Centro,+17135550152,600
";

async fn import(app: &Router, cookie: &str, csv: &str, preview: bool) -> Value {
    let body = json!({ "csv": csv, "preview": preview });
    let (status, report) = post(app, cookie, "/api/ledger/import", body).await;
    assert_eq!(status, StatusCode::OK);
    report
}

async fn google_ads(app: &Router, cookie: &str) -> Value {
    let (_, campaigns) = get(app, cookie, "/api/campaigns").await;
    let mut rows = campaigns.as_array().unwrap().iter();
    rows.find(|row| row["campaign"] == "Google Ads")
        .unwrap()
        .clone()
}

#[sqlx::test]
async fn importar_el_ejemplo_da_540_y_3_6_y_repetirlo_no_cambia_nada(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "jordan").await;
    let before = google_ads(&app, &cookie).await;
    assert!(before["spend_cents"].is_null() && before["return_hundredths"].is_null());

    let report = import(&app, &cookie, EXAMPLE, true).await;
    assert_eq!(
        report,
        json!({ "added": 4, "unchanged": 0, "errors": [], "saved": false })
    );
    assert_eq!(
        google_ads(&app, &cookie).await,
        before,
        "comprobar no guarda"
    );

    let report = import(&app, &cookie, EXAMPLE, false).await;
    assert_eq!(
        report,
        json!({ "added": 4, "unchanged": 0, "errors": [], "saved": true })
    );
    let after = google_ads(&app, &cookie).await;
    assert_eq!(after["spend_cents"], 15_000);
    assert_eq!(after["net_cents"], 54_000);
    assert_eq!(after["return_hundredths"], 360);

    let report = import(&app, &cookie, EXAMPLE, false).await;
    assert_eq!(
        report,
        json!({ "added": 0, "unchanged": 4, "errors": [], "saved": true })
    );
    assert_eq!(google_ads(&app, &cookie).await, after);

    // Dos importaciones a la vez tampoco duplican.
    let second = EXAMPLE
        .replace("p-1", "p-9")
        .replace("g-", "h-")
        .replace("r-1", "r-9");
    tokio::join!(
        import(&app, &cookie, &second, false),
        import(&app, &cookie, &second, false)
    );
    assert_eq!(google_ads(&app, &cookie).await["net_cents"], 108_000);
}

#[sqlx::test]
async fn un_solo_error_impide_guardar_y_dice_la_linea(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "jordan").await;
    import(&app, &cookie, EXAMPLE, false).await;
    let before = google_ads(&app, &cookie).await;
    let report = import(
        &app,
        &cookie,
        "id,kind,date,location,reference,amount
ok,spend,2026-12-02,Taller Centro,Google Ads,10
a,otro,2026-12-02,Taller Centro,Google Ads,10
b,spend,02/12/2026,Taller Centro,Google Ads,10
c,spend,2026-12-02,Taller Centro,Google Ads,\"1,50\"
d,spend,2026-12-02,Clínica Jacaranda,Google Ads,10
e,payment,2026-12-02,Taller Centro,+17135550100,10
f,refund,2026-12-02,Taller Centro,no-existe,10
g-1,spend,2026-12-02,Taller Centro,Google Ads,999
h,refund,2026-12-13,Taller Centro,p-1,540.01
i,spend,2026-12-02
",
        false,
    )
    .await;
    assert_eq!(report["saved"], false);
    let problems: Vec<_> = report["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| {
            (
                error["line"].as_u64().unwrap(),
                error["problem"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        problems,
        [
            (3, "bad_row"),
            (4, "bad_date"),
            (5, "bad_amount"),
            (6, "unknown_location"),
            (7, "unknown_contact"),
            (8, "unknown_payment"),
            (9, "conflicting_id"),
            (10, "refund_too_large"),
            (11, "bad_row"),
        ]
    );
    assert_eq!(google_ads(&app, &cookie).await, before);
}

#[sqlx::test]
async fn los_movimientos_suman_los_totales_y_lo_desconocido_no_es_cero(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "elena").await;
    let (_, campaigns) = get(&app, &cookie, "/api/campaigns").await;
    let (_, entries) = get(&app, &cookie, "/api/ledger").await;
    for row in campaigns.as_array().unwrap() {
        let sum = |kind: &str| -> i64 {
            let own = entries.as_array().unwrap().iter();
            own.filter(|entry| entry["kind"] == kind && entry["campaign"] == row["campaign"])
                .map(|entry| entry["amount_cents"].as_i64().unwrap())
                .sum()
        };
        assert_eq!(row["paid_cents"], sum("payment"), "{row}");
        assert_eq!(row["refunded_cents"], sum("refund"), "{row}");
        assert_eq!(
            row["spend_cents"].as_i64().unwrap_or(0),
            sum("spend"),
            "{row}"
        );
        let known = match row["campaign"].as_str() {
            Some("Google Ads") => (true, true),
            // A una sede le falta el gasto: se ve lo anotado, pero no un retorno inflado.
            Some("Facebook") => (true, false),
            // Gasto cero conocido: no se puede dividir.
            Some("Google Business Profile") => (true, false),
            _ => (false, false),
        };
        let shown = (
            row["spend_cents"].is_i64(),
            row["return_hundredths"].is_i64(),
        );
        assert_eq!(shown, known, "{row}");
    }
}

#[sqlx::test]
async fn las_llamadas_cuadran_por_campana_y_por_sede(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "elena").await;
    let (status, _) = post(&app, "", "/api/demo/morning", Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, campaigns) = get(&app, &cookie, "/api/campaigns").await;
    let (_, places) = get(&app, &cookie, "/api/locations").await;
    let (_, inbox) = get(&app, &cookie, "/api/tasks").await;
    let sum = |rows: &Value, field: &str| -> i64 {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| row[field].as_i64().unwrap())
            .sum()
    };
    // Una llamada desviada a un segundo destino cuenta una sola vez.
    assert_eq!((sum(&campaigns, "calls"), sum(&places, "calls")), (51, 51));
    assert_eq!(sum(&campaigns, "lost_calls"), sum(&places, "lost_calls"));
    let pending = sum(&places, "lost_calls") + sum(&places, "unconfirmed_calls");
    assert_eq!(sum(&inbox["tasks"], "calls"), pending);
    assert_eq!(
        sum(&places, "open_tasks"),
        inbox["tasks"].as_array().unwrap().len() as i64
    );

    let other = login(&app, "jordan").await;
    let (_, places) = get(&app, &other, "/api/locations").await;
    assert_eq!(
        (places.as_array().unwrap().len(), sum(&places, "calls")),
        (2, 0)
    );
}

#[sqlx::test]
async fn la_oferta_depende_de_cada_clinica_y_no_de_la_red(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "jordan").await;
    let (_, offers) = get(&app, &cookie, "/api/offer").await;
    // 100 → 105 y 200 → 150: la red ahorra un 15 % y aun así no vale.
    assert_eq!(offers[0]["network_savings_bp"], 1_500);
    assert_eq!(offers[0]["verdict"], "pays_more");
    let shop = |number: u128| format!("/api/offer/{}", Uuid::from_u128((2 << 64) + number));
    let cost = |current: Option<i64>, proposed: i64| {
        Some(json!({ "current_cents": current, "proposed_cents": proposed }))
    };
    for (body, expected) in [
        (cost(Some(10_000), 9_000), "saves"),
        (cost(None, 9_000), "pending"),
    ] {
        let (status, ..) = send(&app, &cookie, "PUT", &shop(1), body).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, offers) = get(&app, &cookie, "/api/offer").await;
        assert_eq!(offers[0]["verdict"], expected);
    }
    let (status, ..) = send(&app, &cookie, "PUT", &shop(1), cost(Some(-1), 0)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    for (name, expected) in [
        ("elena", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::FORBIDDEN),
        ("lucia", StatusCode::FORBIDDEN),
    ] {
        let cookie = login(&app, name).await;
        let (status, ..) = send(&app, &cookie, "PUT", &shop(1), cost(None, 0)).await;
        assert_eq!(status, expected, "{name}");
        if expected == StatusCode::FORBIDDEN {
            let body = json!({ "csv": EXAMPLE, "preview": false });
            let (status, _) = post(&app, &cookie, "/api/ledger/import", body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{name}");
        }
    }
    let owner = login(&app, "elena").await;
    let report = import(&app, &owner, EXAMPLE, false).await;
    assert_eq!(report["errors"][0]["problem"], "unknown_location");
}

#[sqlx::test]
async fn una_importacion_se_anota_una_vez_y_solo_en_sus_clinicas(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "jordan").await;
    import(&app, &cookie, EXAMPLE, true).await;
    import(&app, &cookie, EXAMPLE, false).await;
    // Repetirla no añade nada, así que no se anota.
    import(&app, &cookie, EXAMPLE, false).await;

    let (_, log) = get(&app, &cookie, "/api/activity?kind=import").await;
    let mut seen: Vec<_> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["location"].as_str().unwrap(), entry["added"].as_i64()))
        .collect();
    seen.sort_unstable();
    assert_eq!(
        seen,
        [("Taller Centro", Some(3)), ("Taller Norte", Some(1))]
    );
    // Dirección de otra empresa no se entera.
    let owner = login(&app, "elena").await;
    let (_, log) = get(&app, &owner, "/api/activity?kind=import").await;
    assert_eq!(log["entries"], json!([]));
}
