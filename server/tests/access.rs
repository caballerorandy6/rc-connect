//! Cada rol contra el servidor y una base de datos reales, también yendo directo a la dirección.

mod common;

use std::path::Path;

use axum::http::StatusCode;
use common::{demo, get, login, post, try_login};
use rc_connect::{routes, seed};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PRIVATE: [&str; 10] = [
    "/api/me",
    "/api/contacts",
    "/api/calls",
    "/api/tasks",
    "/api/ledger",
    "/api/campaigns",
    "/api/locations",
    "/api/offer",
    "/api/activity",
    "/api/platform/organizations",
];

/// Primer contacto de una sede, que es también el que tiene pago y grabación.
fn contact(organization: u128, location: u128) -> Uuid {
    Uuid::from_u128((organization << 64) + (location << 16) + 1)
}

/// Valores distintos de un campo, en orden de aparición.
fn distinct<'a>(rows: &'a Value, field: &str) -> Vec<&'a str> {
    let mut values: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row[field].as_str().unwrap())
        .collect();
    values.dedup();
    values
}

#[sqlx::test]
async fn sin_sesion_no_se_ve_nada(pool: PgPool) {
    let app = demo(&pool).await;
    let direct = [
        format!("/api/contacts/{}", contact(1, 1)),
        format!("/api/recordings/{}/audio", contact(1, 1)),
    ];
    for path in PRIVATE
        .iter()
        .copied()
        .chain(direct.iter().map(String::as_str))
    {
        for cookie in ["", "rc_session=inventada"] {
            assert_eq!(
                get(&app, cookie, path).await.0,
                StatusCode::UNAUTHORIZED,
                "{path}"
            );
        }
    }
}

#[sqlx::test]
async fn el_rechazo_no_dice_si_el_correo_existe_y_frena_los_intentos(pool: PgPool) {
    let app = demo(&pool).await;
    let known = try_login(&app, "elena@demo.example", "incorrecta").await;
    let unknown = try_login(&app, "nadie@demo.example", "incorrecta").await;
    assert_eq!(known.0, StatusCode::UNAUTHORIZED);
    assert_eq!(known, unknown);

    for _ in 0..9 {
        let (status, ..) = try_login(&app, "ELENA@demo.example", "incorrecta").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, ..) = try_login(&app, "elena@demo.example", seed::PASSWORD).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // El bloqueo es por correo: no deja fuera a los demás.
    login(&app, "marcos").await;
}

#[sqlx::test]
async fn salir_y_caducar_invalidan_la_sesion(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "elena").await;
    assert_eq!(get(&app, &cookie, "/api/me").await.0, StatusCode::OK);
    let (status, _) = post(&app, &cookie, "/api/logout", Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        get(&app, &cookie, "/api/me").await.0,
        StatusCode::UNAUTHORIZED
    );

    let cookie = login(&app, "elena").await;
    sqlx::query("UPDATE sessions SET expires_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        get(&app, &cookie, "/api/me").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn la_cookie_no_es_accesible_y_las_cuentas_de_demo_no_valen_fuera(pool: PgPool) {
    let app = demo(&pool).await;
    let (_, cookie, _) = try_login(&app, "elena@demo.example", seed::PASSWORD).await;
    let cookie = cookie.unwrap();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );

    let production = routes::app(pool, false, None, None, Path::new("no-existe"));
    let (status, ..) = try_login(&production, "elena@demo.example", seed::PASSWORD).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let session = cookie.split(';').next().unwrap();
    assert_eq!(
        get(&production, session, "/api/me").await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get(&production, "", "/api/demo/people").await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn recepcion_solo_ve_los_contactos_de_su_sede(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "lucia").await;
    let (status, contacts) = get(&app, &cookie, "/api/contacts").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(contacts.as_array().unwrap().len(), 3);
    assert_eq!(distinct(&contacts, "location"), ["Clínica Jacaranda"]);
    // No puede escuchar, así que ni siquiera se le dice que hay grabación.
    assert!(
        contacts
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["recording_id"].is_null())
    );

    for (organization, location, expected) in [
        (1, 1, StatusCode::OK),
        (1, 2, StatusCode::NOT_FOUND),
        (2, 1, StatusCode::NOT_FOUND),
    ] {
        let path = format!("/api/contacts/{}", contact(organization, location));
        assert_eq!(get(&app, &cookie, &path).await.0, expected, "{path}");
    }
    for path in [
        "/api/ledger",
        "/api/campaigns",
        "/api/activity",
        "/api/platform/organizations",
    ] {
        assert_eq!(
            get(&app, &cookie, path).await.0,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
}

#[sqlx::test]
async fn una_empresa_no_ve_nada_de_la_otra(pool: PgPool) {
    let app = demo(&pool).await;
    for (name, other, locations) in [("elena", 2, 17), ("jordan", 1, 2)] {
        let cookie = login(&app, name).await;
        let (_, contacts) = get(&app, &cookie, "/api/contacts").await;
        let own = distinct(&contacts, "location");
        assert_eq!(own.len(), locations);
        let (_, entries) = get(&app, &cookie, "/api/ledger").await;
        assert!(
            distinct(&entries, "location")
                .iter()
                .all(|location| own.contains(location))
        );
        let (_, campaigns) = get(&app, &cookie, "/api/campaigns").await;
        assert_eq!(distinct(&campaigns, "organization").len(), 1);

        for path in [
            format!("/api/contacts/{}", contact(other, 1)),
            format!("/api/recordings/{}/audio", contact(other, 1)),
        ] {
            assert_eq!(
                get(&app, &cookie, &path).await.0,
                StatusCode::NOT_FOUND,
                "{name} {path}"
            );
        }
    }
}

#[sqlx::test]
async fn marketing_ve_resultados_sin_identidad_audio_ni_notas(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "nadia").await;
    let (status, campaigns) = get(&app, &cookie, "/api/campaigns").await;
    assert_eq!(status, StatusCode::OK);
    let total: i64 = campaigns
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let mut fields: Vec<_> = row.as_object().unwrap().keys().cloned().collect();
            fields.sort();
            assert_eq!(
                fields,
                [
                    "calls",
                    "campaign",
                    "contacts",
                    "locations_without_spend",
                    "lost_calls",
                    "net_cents",
                    "organization",
                    "paid_cents",
                    "refunded_cents",
                    "return_hundredths",
                    "spend_cents"
                ]
            );
            row["contacts"].as_i64().unwrap()
        })
        .sum();
    assert_eq!(total, 17 * 3);

    for path in [
        "/api/contacts",
        "/api/ledger",
        "/api/offer",
        "/api/activity",
    ] {
        assert_eq!(
            get(&app, &cookie, path).await.0,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    let contact_path = format!("/api/contacts/{}", contact(1, 1));
    assert_eq!(
        get(&app, &cookie, &contact_path).await.0,
        StatusCode::FORBIDDEN
    );
    let audio = format!("/api/recordings/{}/audio", contact(1, 1));
    assert_eq!(get(&app, &cookie, &audio).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn el_administrador_de_plataforma_no_ve_pacientes_ni_grabaciones(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "alex").await;
    let (status, organizations) = get(&app, &cookie, "/api/platform/organizations").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(organizations.as_array().unwrap().len(), 2);
    for path in [
        "/api/contacts",
        "/api/ledger",
        "/api/campaigns",
        "/api/activity",
    ] {
        assert_eq!(
            get(&app, &cookie, path).await.0,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    let audio = format!("/api/recordings/{}/audio", contact(1, 1));
    assert_eq!(get(&app, &cookie, &audio).await.0, StatusCode::NOT_FOUND);

    let owner = login(&app, "elena").await;
    let (status, _) = get(&app, &owner, "/api/platform/organizations").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn escuchar_depende_de_la_sede_y_queda_registrado(pool: PgPool) {
    let app = demo(&pool).await;
    let marcos = login(&app, "marcos").await;
    let audio = |location| format!("/api/recordings/{}/audio", contact(1, location));
    assert_eq!(get(&app, &marcos, &audio(1)).await.0, StatusCode::OK);
    assert_eq!(get(&app, &marcos, &audio(2)).await.0, StatusCode::FORBIDDEN);
    // Fuera de sus sedes no existe para él.
    assert_eq!(get(&app, &marcos, &audio(3)).await.0, StatusCode::NOT_FOUND);

    let (_, contacts) = get(&app, &marcos, "/api/contacts").await;
    let with_audio: Vec<_> = contacts
        .as_array()
        .unwrap()
        .iter()
        .filter(|contact| !contact["recording_id"].is_null())
        .map(|contact| contact["location"].as_str().unwrap())
        .collect();
    assert_eq!(with_audio, ["Clínica Jacaranda"]);

    // Quien supervisa ve la actividad de sus sedes, pero no quién escucha.
    let (status, own) = get(&app, &marcos, "/api/activity").await;
    assert_eq!((status, &own["entries"]), (StatusCode::OK, &json!([])));
    let elena = login(&app, "elena").await;
    let (_, log) = get(&app, &elena, "/api/activity?kind=listen").await;
    let entries: Vec<_> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["person"].as_str().unwrap(),
                row["location"].as_str().unwrap(),
                row["allowed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            ("Marcos Vidal", "Clínica Magnolia", false),
            ("Marcos Vidal", "Clínica Jacaranda", true),
        ]
    );
    let jordan = login(&app, "jordan").await;
    let (_, log) = get(&app, &jordan, "/api/activity?kind=listen").await;
    assert_eq!(log["entries"], json!([]));
}

#[sqlx::test]
async fn una_persona_puede_tener_un_rol_distinto_en_cada_sede(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "tomas").await;
    let (_, me) = get(&app, &cookie, "/api/me").await;
    assert_eq!(
        distinct(&me["memberships"], "role"),
        ["supervisor", "reception"]
    );
    let (_, contacts) = get(&app, &cookie, "/api/contacts").await;
    assert_eq!(
        distinct(&contacts, "location"),
        ["Clínica Cedro", "Clínica Laurel"]
    );
    let audio = |location| format!("/api/recordings/{}/audio", contact(1, location));
    assert_eq!(get(&app, &cookie, &audio(3)).await.0, StatusCode::OK);
    assert_eq!(get(&app, &cookie, &audio(4)).await.0, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn la_base_de_datos_impide_mezclar_empresas(pool: PgPool) {
    seed::ensure_seeded(&pool).await.unwrap();
    // Un contacto de la primera empresa no puede pasar a una sede de la segunda.
    let moved = sqlx::query("UPDATE contacts SET location_id = $1 WHERE id = $2")
        .bind(Uuid::from_u128((2 << 64) + 1))
        .bind(contact(1, 3))
        .execute(&pool)
        .await;
    assert!(moved.is_err());
}

#[sqlx::test]
async fn reiniciar_la_demo_no_cierra_la_sesion(pool: PgPool) {
    let app = demo(&pool).await;
    let cookie = login(&app, "elena").await;
    seed::reset(&pool).await.unwrap();
    assert_eq!(get(&app, &cookie, "/api/contacts").await.0, StatusCode::OK);
}
