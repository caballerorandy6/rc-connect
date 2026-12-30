//! Cuentas: quién las crea, qué permisos se dan y cómo se cambia la contraseña.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, send, try_login};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn team(app: &Router, cookie: &str) -> Value {
    let (status, teams) = get(app, cookie, "/api/people").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(teams.as_array().unwrap().len(), 1);
    teams[0].clone()
}

fn person<'a>(team: &'a Value, name: &str) -> &'a Value {
    let people = team["people"].as_array().unwrap();
    people.iter().find(|person| person["name"] == name).unwrap()
}

fn reception(location: &Value) -> Value {
    json!([{ "location_id": location, "role": "reception", "can_hear_recordings": false }])
}

async fn sign_in(app: &Router, email: &str, password: &str) -> String {
    let (status, cookie, _) = try_login(app, email, password).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    cookie.unwrap().split(';').next().unwrap().to_owned()
}

#[sqlx::test]
async fn direccion_crea_una_cuenta_y_la_persona_pone_su_contraseña(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let red = team(&app, &elena).await;
    assert_eq!(red["locations"].as_array().unwrap().len(), 17);
    assert_eq!(red["people"].as_array().unwrap().len(), 5);
    assert_eq!(person(&red, "Elena Duarte")["is_you"], true);
    let jacaranda = &red["locations"][0]["id"];

    let new = json!({
        "organization_id": red["organization_id"], "name": " Sara Nueva ",
        "email": "Sara@Demo.example", "access": reception(jacaranda),
    });
    let (status, made) = post(&app, &elena, "/api/people", new.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let temporary = made["password"].as_str().unwrap();
    assert_eq!(temporary.len(), 19);
    assert_eq!(
        post(&app, &elena, "/api/people", new).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        person(&team(&app, &elena).await, "Sara Nueva")["pending"],
        true
    );
    // Atiende una clínica: recibe el primer puesto de teléfono libre.
    assert_eq!(
        person(&team(&app, &elena).await, "Sara Nueva")["extension"],
        "105"
    );

    // Con la temporal entra, pero no ve nada hasta poner la suya.
    let sara = sign_in(&app, "sara@demo.example", temporary).await;
    assert_eq!(
        get(&app, &sara, "/api/me").await.1["must_change_password"],
        true
    );
    assert_eq!(
        get(&app, &sara, "/api/contacts").await.0,
        StatusCode::FORBIDDEN
    );
    let other = sign_in(&app, "sara@demo.example", temporary).await;
    let change = |current: &str, new: &str| json!({ "current": current, "new": new });
    for body in [
        change("no-es-esta", "una clave bien larga"),
        change(temporary, "corta"),
        change(temporary, temporary),
    ] {
        assert_eq!(
            post(&app, &sara, "/api/password", body).await.0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let good = change(temporary, "una clave bien larga");
    assert_eq!(
        post(&app, &sara, "/api/password", good).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        get(&app, &sara, "/api/me").await.1["must_change_password"],
        false
    );
    assert_eq!(
        get(&app, &sara, "/api/contacts")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // La otra sesión se cierra y la temporal deja de valer.
    assert_eq!(
        get(&app, &other, "/api/me").await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        try_login(&app, "sara@demo.example", temporary).await.0,
        StatusCode::UNAUTHORIZED
    );
    sign_in(&app, "sara@demo.example", "una clave bien larga").await;
    assert_eq!(
        person(&team(&app, &elena).await, "Sara Nueva")["pending"],
        false
    );

    let (_, log) = get(&app, &elena, "/api/activity?kind=account").await;
    let told: Vec<_> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["person"].as_str().unwrap(),
                entry["change"].as_str().unwrap(),
                entry["about"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            ("Sara Nueva", "password", "Sara Nueva"),
            ("Elena Duarte", "created", "Sara Nueva")
        ]
    );
    // Supervisión no ve quién crea cuentas.
    let marcos = login(&app, "marcos").await;
    let (_, log) = get(&app, &marcos, "/api/activity?kind=account").await;
    assert_eq!(log["entries"], json!([]));

    // Reiniciar la demo se lleva las cuentas creadas en ella.
    assert_eq!(
        post(&app, "", "/api/demo/reset", json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    let again = try_login(&app, "sara@demo.example", "una clave bien larga")
        .await
        .0;
    assert_eq!(again, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn solo_direccion_y_solo_en_su_empresa(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let red = team(&app, &elena).await;
    let org = &red["organization_id"];
    let jacaranda = &red["locations"][0]["id"];
    let new = |access: Value| json!({ "organization_id": org, "name": "Sara Nueva", "email": "sara@demo.example", "access": access });
    for name in ["marcos", "lucia", "nadia", "alex"] {
        let cookie = login(&app, name).await;
        assert_eq!(
            get(&app, &cookie, "/api/people").await.0,
            StatusCode::FORBIDDEN,
            "{name}"
        );
        let made = post(&app, &cookie, "/api/people", new(reception(jacaranda)))
            .await
            .0;
        assert_eq!(made, StatusCode::FORBIDDEN, "{name}");
    }
    let jordan = login(&app, "jordan").await;
    let taller = team(&app, &jordan).await;
    assert_eq!(taller["people"].as_array().unwrap().len(), 1);
    let made = post(&app, &jordan, "/api/people", new(reception(jacaranda)))
        .await
        .0;
    assert_eq!(made, StatusCode::NOT_FOUND);

    let entry = |location: &Value, role: &str, hears: bool| json!([{ "location_id": location, "role": role, "can_hear_recordings": hears }]);
    for wrong in [
        json!([]),
        entry(&Value::Null, "owner", false),
        entry(&Value::Null, "reception", false),
        entry(&Value::Null, "marketing", true),
        entry(&taller["locations"][0]["id"], "reception", false),
    ] {
        let made = post(&app, &elena, "/api/people", new(wrong.clone()))
            .await
            .0;
        assert_eq!(made, StatusCode::UNPROCESSABLE_ENTITY, "{wrong}");
    }
    for (name, email) in [
        ("", "sara@demo.example"),
        ("Sara", "sin-arroba"),
        ("Sara", "elena@demo.example"),
    ] {
        let body = json!({ "organization_id": org, "name": name, "email": email, "access": reception(jacaranda) });
        assert_eq!(
            post(&app, &elena, "/api/people", body).await.0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    // Ni a sí misma, ni a alguien de otra empresa.
    let set = async |id: &Value, access: Value| {
        let path = format!("/api/people/{}/access", id.as_str().unwrap());
        let body = json!({ "organization_id": org, "access": access });
        send(&app, &elena, "PUT", &path, Some(body)).await.0
    };
    assert_eq!(
        set(&person(&red, "Elena Duarte")["id"], json!([])).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        set(&taller["people"][0]["id"], json!([])).await,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn cambiar_permisos_quitar_el_acceso_y_dar_otra_contraseña(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let red = team(&app, &elena).await;
    let org = &red["organization_id"];
    let jacaranda = &red["locations"][0]["id"];
    let id = |name: &str| person(&red, name)["id"].as_str().unwrap().to_owned();
    let set = async |name: &str, access: Value| {
        let body = json!({ "organization_id": org, "access": access });
        send(
            &app,
            &elena,
            "PUT",
            &format!("/api/people/{}/access", id(name)),
            Some(body),
        )
        .await
        .0
    };

    // Marcos pasa de supervisar dos clínicas a recepción en una.
    let marcos = login(&app, "marcos").await;
    assert_eq!(get(&app, &marcos, "/api/clinics").await.0, StatusCode::OK);
    assert_eq!(
        set("Marcos Vidal", reception(jacaranda)).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        get(&app, &marcos, "/api/clinics").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        get(&app, &marcos, "/api/contacts")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        person(&team(&app, &elena).await, "Marcos Vidal")["access"],
        reception(jacaranda)
    );

    // Lucía deja la empresa: su sesión se cierra y ya no ve nada.
    let lucia = login(&app, "lucia").await;
    assert_eq!(set("Lucía Ferrer", json!([])).await, StatusCode::NO_CONTENT);
    assert_eq!(
        get(&app, &lucia, "/api/me").await.0,
        StatusCode::UNAUTHORIZED
    );
    let lucia = login(&app, "lucia").await;
    assert_eq!(
        get(&app, &lucia, "/api/contacts").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        team(&app, &elena).await["people"].as_array().unwrap().len(),
        4
    );

    // Otra contraseña temporal para Tomás.
    let tomas = login(&app, "tomas").await;
    let reset = async |name: &str| {
        let path = format!("/api/people/{}/password", id(name));
        post(&app, &elena, &path, json!({ "organization_id": org })).await
    };
    // Si había perdido el móvil, la contraseña temporal le quita también el segundo paso.
    sqlx::query(
        "UPDATE users SET totp_secret = 'x', totp_last_step = 1 WHERE email = 'tomas@demo.example'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, made) = reset("Tomás Rey").await;
    assert_eq!(status, StatusCode::OK);
    let still: bool = sqlx::query_scalar(
        "SELECT totp_secret IS NOT NULL OR totp_last_step IS NOT NULL FROM users WHERE email = 'tomas@demo.example'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!still);
    assert_eq!(
        get(&app, &tomas, "/api/me").await.0,
        StatusCode::UNAUTHORIZED
    );
    let old = try_login(&app, "tomas@demo.example", rc_connect::seed::PASSWORD)
        .await
        .0;
    assert_eq!(old, StatusCode::UNAUTHORIZED);
    let tomas = sign_in(
        &app,
        "tomas@demo.example",
        made["password"].as_str().unwrap(),
    )
    .await;
    assert_eq!(
        get(&app, &tomas, "/api/me").await.1["must_change_password"],
        true
    );

    // Si también trabaja en otra empresa, su contraseña no es de esta dirección.
    sqlx::query(
        "INSERT INTO memberships (user_id, organization_id, location_id, role)
         SELECT u.id, l.organization_id, l.id, 'reception' FROM users u, locations l
         WHERE u.email = 'nadia@demo.example' AND l.name = 'Taller Centro'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(reset("Nadia Soto").await.0, StatusCode::FORBIDDEN);
    assert_eq!(reset("Elena Duarte").await.0, StatusCode::FORBIDDEN);

    let (_, log) = get(&app, &elena, "/api/activity?kind=account").await;
    let told: Vec<_> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["change"].as_str().unwrap(),
                entry["about"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            ("password_reset", "Tomás Rey"),
            ("removed", "Lucía Ferrer"),
            ("access", "Marcos Vidal")
        ]
    );
}

#[sqlx::test]
async fn en_un_servidor_vacio_se_da_de_alta_la_primera_empresa_con_su_direccion(pool: PgPool) {
    use rc_connect::{people, routes};
    let app = routes::app(
        pool.clone(),
        false,
        None,
        None,
        std::path::Path::new("no-existe"),
    );
    let temporary = people::first_owner(&pool, " Red de Prueba ", " Ana Dueña ", "Ana@Red.example")
        .await
        .unwrap();
    assert_eq!(temporary.len(), 19);
    // Ni la empresa ni el correo se repiten, y lo que no vale no deja nada a medias.
    for (organization, name, email) in [
        ("Red de Prueba", "Otra", "otra@red.example"),
        ("Otra Red", "Ana", "ana@red.example"),
        ("", "Ana", "nueva@red.example"),
        ("Tercera Red", "", "nueva@red.example"),
        ("Tercera Red", "Ana", "sin-arroba"),
    ] {
        assert!(
            people::first_owner(&pool, organization, name, email)
                .await
                .is_err()
        );
    }
    let organizations: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(organizations, 1);

    // Entra con la temporal, pone la suya y ve su empresa, todavía sin clínicas ni nadie más.
    let ana = sign_in(&app, "ana@red.example", &temporary).await;
    assert_eq!(
        get(&app, &ana, "/api/people").await.0,
        StatusCode::FORBIDDEN
    );
    let change = json!({ "current": temporary, "new": "una frase larga y propia 7" });
    assert_eq!(
        post(&app, &ana, "/api/password", change).await.0,
        StatusCode::NO_CONTENT
    );
    let ana = sign_in(&app, "ana@red.example", "una frase larga y propia 7").await;
    let red = team(&app, &ana).await;
    assert_eq!(red["organization"], "Red de Prueba");
    assert_eq!(red["locations"].as_array().unwrap().len(), 0);
    assert_eq!(red["people"].as_array().unwrap().len(), 1);
    assert_eq!(person(&red, "Ana Dueña")["is_you"], true);
    assert_eq!(person(&red, "Ana Dueña")["extension"], "101");
}

#[sqlx::test]
async fn el_puesto_de_telefono_va_con_los_permisos(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let red = team(&app, &elena).await;
    let organization = &red["organization_id"];
    let jacaranda = &red["locations"][0]["id"];
    // Marketing no atiende llamadas: sin puesto.
    assert_eq!(person(&red, "Nadia Soto")["extension"], Value::Null);
    assert_eq!(person(&red, "Lucía Ferrer")["extension"], "101");

    let nadia = person(&red, "Nadia Soto")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/api/people/{nadia}/access");
    let set = |access: Value| json!({ "organization_id": organization, "access": access });
    let (status, _, _) = send(&app, &elena, "PUT", &path, Some(set(reception(jacaranda)))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        person(&team(&app, &elena).await, "Nadia Soto")["extension"],
        "105"
    );
    // Guardar otra vez lo mismo no le cambia el puesto.
    send(&app, &elena, "PUT", &path, Some(set(reception(jacaranda)))).await;
    assert_eq!(
        person(&team(&app, &elena).await, "Nadia Soto")["extension"],
        "105"
    );

    // Al volver a marketing lo deja libre para la siguiente persona.
    let marketing =
        json!([{ "location_id": null, "role": "marketing", "can_hear_recordings": false }]);
    send(&app, &elena, "PUT", &path, Some(set(marketing))).await;
    assert_eq!(
        person(&team(&app, &elena).await, "Nadia Soto")["extension"],
        Value::Null
    );

    // Sin puestos libres no se crea la cuenta a medias.
    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, extension)
         SELECT gen_random_uuid(), 'Relleno ' || n, 'relleno' || n || '@demo.example', 'x', n::text
         FROM generate_series(105, 199) n",
    )
    .execute(&pool)
    .await
    .unwrap();
    let new = json!({ "organization_id": organization, "name": "Sin Puesto", "email": "sin@demo.example", "access": reception(jacaranda) });
    assert_eq!(
        post(&app, &elena, "/api/people", new).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let made: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE email = 'sin@demo.example'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(made, 0);
}

#[sqlx::test]
async fn quien_administra_el_servicio_entra_en_un_servidor_vacio_y_no_ve_datos(pool: PgPool) {
    use rc_connect::{people, routes};
    let app = routes::app(
        pool.clone(),
        false,
        None,
        None,
        std::path::Path::new("no-existe"),
    );
    let temporary = people::platform_admin(&pool, " Sam Admin ", "Sam@Servicio.example")
        .await
        .unwrap();
    assert!(
        people::platform_admin(&pool, "Otra", "sam@servicio.example")
            .await
            .is_err()
    );
    assert!(
        people::platform_admin(&pool, "", "otra@servicio.example")
            .await
            .is_err()
    );

    let sam = sign_in(&app, "sam@servicio.example", &temporary).await;
    let change = json!({ "current": temporary, "new": "una frase larga y propia 8" });
    assert_eq!(
        post(&app, &sam, "/api/password", change).await.0,
        StatusCode::NO_CONTENT
    );
    let sam = sign_in(&app, "sam@servicio.example", "una frase larga y propia 8").await;
    let (status, me) = get(&app, &sam, "/api/me").await;
    assert_eq!(
        (status, &me["is_platform_admin"]),
        (StatusCode::OK, &json!(true))
    );
    assert_eq!(
        get(&app, &sam, "/api/platform/clinics").await.0,
        StatusCode::OK
    );
    assert_eq!(
        get(&app, &sam, "/api/contacts").await.0,
        StatusCode::FORBIDDEN
    );
}
