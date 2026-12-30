//! Los números de cada clínica: quién los pone y qué recibe la centralita.

mod common;

use axum::http::StatusCode;
use common::{demo, get, login, post, send};
use rc_connect::voice::write_hours;
use serde_json::{Value, json};
use sqlx::PgPool;

#[sqlx::test]
async fn quien_administra_el_servicio_pone_los_numeros_de_una_clinica_nueva(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let alex = login(&app, "alex").await;
    let (_, red) = get(&app, &elena, "/api/people").await;
    let new = json!({ "organization_id": red[0]["organization_id"], "name": "Clínica Olmo" });
    let (_, made) = post(&app, &elena, "/api/clinics", new).await;
    let id = made["id"].as_str().unwrap().to_owned();
    let path = format!("/api/platform/clinics/{id}/numbers");
    let put =
        async |cookie: &str, body: Value| send(&app, cookie, "PUT", &path, Some(body)).await.0;
    let origin = |number: &str, source: &str| json!({ "number": number, "source": source, "campaign": " Google Ads " });
    let numbers = json!({
        "voice": ["+17135550201"], "fax_number": "+17135550202", "sms_number": "+17135550201",
        "tracking": [origin("+17135550203", "google_ads"), origin("+17135550204", "location_extension"), origin("+17135550205", "facebook")],
    });

    // Ni dirección puede ponerse números: no los ha contratado ella.
    assert_eq!(put(&elena, numbers.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(
        get(&app, &elena, "/api/platform/clinics").await.0,
        StatusCode::FORBIDDEN
    );

    let (status, all) = get(&app, &alex, "/api/platform/clinics").await;
    assert_eq!(status, StatusCode::OK);
    let olmo = |all: &Value| {
        all.as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id.as_str())
            .unwrap()
            .clone()
    };
    assert_eq!(olmo(&all)["voice"], json!([]));
    assert_eq!(olmo(&all)["organization"], "Red de Clínicas Demo");

    assert_eq!(put(&alex, numbers.clone()).await, StatusCode::NO_CONTENT);
    let (_, all) = get(&app, &alex, "/api/platform/clinics").await;
    let saved = olmo(&all);
    assert_eq!(saved["voice"], json!(["+17135550201"]));
    assert_eq!(saved["fax_number"], "+17135550202");
    assert_eq!(saved["tracking"][0]["campaign"], "Google Ads");
    // La clínica ve su número y queda anotado quién lo puso.
    let (_, clinics) = get(&app, &elena, "/api/clinics").await;
    let seen = clinics
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id.as_str())
        .unwrap();
    assert_eq!(seen["number"], "+17135550201");
    let (_, activity) = get(&app, &elena, "/api/activity").await;
    assert_eq!(activity["entries"][0]["changed"], json!(["numbers"]));

    // Lo que no vale, y un número que ya es de otra clínica, se rechaza sin cambiar nada.
    let other = all
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] != id.as_str())
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let elsewhere = format!("/api/platform/clinics/{other}/numbers");
    let stolen = json!({ "voice": ["+17135550203"], "fax_number": null, "sms_number": null, "tracking": [] });
    assert_eq!(
        send(&app, &alex, "PUT", &elsewhere, Some(stolen)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let bad =
        json!({ "voice": ["7135550201"], "fax_number": null, "sms_number": null, "tracking": [] });
    assert_eq!(put(&alex, bad).await, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, all) = get(&app, &alex, "/api/platform/clinics").await;
    assert_eq!(olmo(&all), saved);

    // La centralita recibe el número de voz y los de origen; sin nadie que atienda, sin puestos.
    let dir = std::env::temp_dir().join(format!("rc-connect-numeros-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    write_hours(&pool, &dir).await.unwrap();
    // Los de origen usan los avisos grabados de la clínica, que van con su número principal.
    for (number, prompts) in [
        ("+17135550201", ""),
        ("+17135550203", "avisos +17135550201\n"),
        ("+17135550204", "avisos +17135550201\n"),
    ] {
        let text = std::fs::read_to_string(dir.join(number)).unwrap();
        let expected = format!("menu 0\ngrabar 0\n{prompts}facturacion 103\n0 99999999999\n");
        assert_eq!(text, expected, "{number}");
    }
    assert!(!dir.join("+17135550202").exists());

    // Quitar un número lo libera para otra clínica.
    let fewer = json!({ "voice": ["+17135550201"], "fax_number": null, "sms_number": null, "tracking": [] });
    assert_eq!(put(&alex, fewer).await, StatusCode::NO_CONTENT);
    let moved = json!({ "voice": ["+17135550203"], "fax_number": null, "sms_number": null, "tracking": [] });
    assert_eq!(
        send(&app, &alex, "PUT", &elsewhere, Some(moved)).await.0,
        StatusCode::NO_CONTENT
    );
    std::fs::remove_dir_all(dir).unwrap();
}
