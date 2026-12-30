//! Los avisos a dirección por accesos fuera de lo normal: cuándo saltan, a quién llegan y qué dicen.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, try_login};
use rc_connect::alerts::{MAX_RECORDINGS, MAX_RECORDS, WRONG_PASSWORDS};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PASSWORDS: &str = "Muchas contraseñas incorrectas en una cuenta";
const RECORDS: &str = "Muchas fichas abiertas en poco tiempo";
const RECORDINGS: &str = "Muchos audios escuchados en poco tiempo";

/// Los avisos anotados, del más antiguo al más reciente.
async fn emails(app: &Router) -> Vec<Value> {
    let (_, body) = get(app, "", "/api/demo/emails").await;
    let mut emails = body.as_array().unwrap().clone();
    emails.reverse();
    emails
}

fn recipients(emails: &[Value]) -> Vec<&str> {
    let mut recipients: Vec<_> = emails
        .iter()
        .map(|email| email["recipient"].as_str().unwrap())
        .collect();
    recipients.sort_unstable();
    recipients
}

fn body_for<'a>(emails: &'a [Value], recipient: &str) -> &'a str {
    emails
        .iter()
        .find(|email| email["recipient"] == recipient)
        .unwrap()["body"]
        .as_str()
        .unwrap()
}

async fn advance(app: &Router, seconds: i64) {
    let step = json!({ "seconds": seconds });
    let (status, _) = post(app, "", "/api/demo/clock/advance", step).await;
    assert_eq!(status, StatusCode::OK);
}

/// Contraseñas incorrectas en esa cuenta. El freno de la pantalla de entrada se quita antes: aquí
/// se prueba el aviso, no el freno.
async fn wrong_passwords(app: &Router, pool: &PgPool, email: &str, times: i64) {
    sqlx::query("DELETE FROM login_attempts")
        .execute(pool)
        .await
        .unwrap();
    for _ in 0..times {
        let (status, ..) = try_login(app, email, "no-es-esta").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

/// La clínica donde esa persona tiene ese papel, con su nombre.
async fn clinic(pool: &PgPool, email: &str, role: &str) -> (Uuid, String) {
    sqlx::query_as(
        "SELECT l.id, l.name FROM memberships m
         JOIN users u ON u.id = m.user_id JOIN locations l ON l.id = m.location_id
         WHERE u.email = $1 AND m.role = $2 ORDER BY l.id LIMIT 1",
    )
    .bind(email)
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Pacientes nuevos en una clínica, con nombre y teléfono reconocibles.
async fn patients(pool: &PgPool, location: Uuid, count: i64) -> Vec<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO contacts (id, organization_id, location_id, name, phone)
         SELECT gen_random_uuid(), l.organization_id, l.id, 'Paciente Secreto ' || n,
                '+1346' || lpad((1000 * (SELECT count(*) FROM contacts) + n)::text, 7, '0')
         FROM locations l, generate_series(1, $2) AS n WHERE l.id = $1
         RETURNING id",
    )
    .bind(location)
    .bind(count)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn open(app: &Router, cookie: &str, contacts: &[Uuid]) {
    for id in contacts {
        let (status, _) = get(app, cookie, &format!("/api/contacts/{id}")).await;
        assert_eq!(status, StatusCode::OK);
    }
}

/// Una conversación grabada de cada paciente.
async fn recordings(pool: &PgPool, contacts: &[Uuid]) -> Vec<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO recordings (id, organization_id, location_id, contact_id)
         SELECT gen_random_uuid(), organization_id, location_id, id FROM contacts
         WHERE id = ANY($1) RETURNING id",
    )
    .bind(contacts)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn listen(app: &Router, cookie: &str, recordings: &[Uuid], expected: StatusCode) {
    for id in recordings {
        let (status, _) = get(app, cookie, &format!("/api/recordings/{id}/audio")).await;
        assert_eq!(status, expected);
    }
}

async fn alerts_seen(app: &Router, cookie: &str) -> Vec<Value> {
    let (status, body) = get(app, cookie, "/api/activity?kind=alert").await;
    assert_eq!(status, StatusCode::OK);
    body["entries"].as_array().unwrap().clone()
}

/// Ningún aviso lleva el nombre ni el teléfono de un paciente.
async fn assert_no_patient_data(pool: &PgPool, emails: &[Value]) {
    let patients: Vec<(String, String)> = sqlx::query_as("SELECT name, phone FROM contacts")
        .fetch_all(pool)
        .await
        .unwrap();
    assert!(!patients.is_empty());
    for email in emails {
        let text = format!("{} {}", email["subject"], email["body"]);
        for (name, phone) in &patients {
            assert!(!text.contains(name.as_str()), "{text}");
            assert!(!text.contains(phone.as_str()), "{text}");
        }
        assert!(!text.contains("Paciente"), "{text}");
    }
}

#[sqlx::test]
async fn cinco_contrasenas_incorrectas_seguidas_avisan_y_solo_una_vez_al_dia(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = "lucia@demo.example";
    // Cuatro, entra bien y otras cuatro: no son cinco seguidas.
    wrong_passwords(&app, &pool, lucia, WRONG_PASSWORDS - 1).await;
    login(&app, "lucia").await;
    wrong_passwords(&app, &pool, lucia, WRONG_PASSWORDS - 1).await;
    assert_eq!(emails(&app).await.len(), 0);
    // Con un correo que no es de nadie no hay a quién avisar.
    wrong_passwords(&app, &pool, "nadie@demo.example", WRONG_PASSWORDS + 2).await;
    assert_eq!(emails(&app).await.len(), 0);

    wrong_passwords(&app, &pool, lucia, 1).await;
    let sent = emails(&app).await;
    // Dirección y quien supervisa su clínica.
    assert_eq!(
        recipients(&sent),
        ["elena@demo.example", "marcos@demo.example"]
    );
    for email in &sent {
        assert_eq!(email["subject"], PASSWORDS);
        let body = email["body"].as_str().unwrap();
        assert!(body.starts_with(
            "Cuenta: Lucía Ferrer\nQué: 5 contraseñas incorrectas seguidas en menos de 15 minutos."
        ));
        assert!(body.contains("\nCuándo: 16 dic 2026, 9:00\nClínica: Clínica Jacaranda\n"));
        assert!(body.contains("Actividad"));
    }
    assert_no_patient_data(&pool, &sent).await;

    // Siguen fallando: hoy no se avisa otra vez.
    wrong_passwords(&app, &pool, lucia, WRONG_PASSWORDS).await;
    advance(&app, 3_600).await;
    wrong_passwords(&app, &pool, lucia, WRONG_PASSWORDS).await;
    assert_eq!(emails(&app).await.len(), 2);
    // Al día siguiente, sí.
    advance(&app, 86_400).await;
    wrong_passwords(&app, &pool, lucia, WRONG_PASSWORDS - 1).await;
    assert_eq!(emails(&app).await.len(), 2);
    wrong_passwords(&app, &pool, lucia, 1).await;
    let sent = emails(&app).await;
    assert_eq!(sent.len(), 4);
    assert!(body_for(&sent[2..], "elena@demo.example").contains("Cuándo: 17 dic 2026, 10:00"));
    // Queda anotado en Actividad, una vez por aviso.
    let elena = login(&app, "elena").await;
    let seen = alerts_seen(&app, &elena).await;
    assert_eq!(seen.len(), 2);
    assert_eq!(
        (
            &seen[0]["alert"],
            &seen[0]["person"],
            &seen[0]["location"],
            &seen[0]["contact"]
        ),
        (
            &json!("passwords"),
            &json!("Lucía Ferrer"),
            &json!("Clínica Jacaranda"),
            &Value::Null
        )
    );
}

#[sqlx::test]
async fn mas_de_cuarenta_fichas_en_una_hora_avisan_sin_datos_de_pacientes(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let (jacaranda, name) = clinic(&pool, "lucia@demo.example", "reception").await;
    assert_eq!(name, "Clínica Jacaranda");
    let contacts = patients(&pool, jacaranda, MAX_RECORDS + 1).await;
    let (most, last) = contacts.split_at(MAX_RECORDS as usize);
    // Justo en el umbral no pasa nada, y volver a abrir las mismas fichas no suma.
    open(&app, &lucia, most).await;
    open(&app, &lucia, most).await;
    assert_eq!(emails(&app).await.len(), 0);

    open(&app, &lucia, last).await;
    let sent = emails(&app).await;
    assert_eq!(
        recipients(&sent),
        ["elena@demo.example", "marcos@demo.example"]
    );
    for email in &sent {
        assert_eq!(email["subject"], RECORDS);
        assert_eq!(
            email["body"].as_str().unwrap(),
            "Quién: Lucía Ferrer\n\
             Qué: abrió más de 40 fichas de paciente distintas en 60 minutos.\n\
             Cuándo: 16 dic 2026, 9:00\n\
             Clínica: Clínica Jacaranda\n\n\
             Míralo en la sección Actividad de la aplicación.\n\
             Este aviso no se repite hoy para esta persona y este motivo."
        );
    }
    assert_no_patient_data(&pool, &sent).await;
    // Más fichas el mismo día: ni otro correo ni otra anotación.
    open(&app, &lucia, &patients(&pool, jacaranda, 5).await).await;
    assert_eq!(emails(&app).await.len(), 2);

    // Lo ven en Actividad dirección y quien supervisa esa clínica, no quien supervisa otra.
    for name in ["elena", "marcos"] {
        let seen = alerts_seen(&app, &login(&app, name).await).await;
        assert_eq!(seen.len(), 1, "{name}");
        assert_eq!(
            (
                &seen[0]["alert"],
                &seen[0]["person"],
                &seen[0]["location"],
                &seen[0]["contact"]
            ),
            (
                &json!("records"),
                &json!("Lucía Ferrer"),
                &json!("Clínica Jacaranda"),
                &Value::Null
            )
        );
    }
    let tomas = login(&app, "tomas").await;
    assert_eq!(alerts_seen(&app, &tomas).await.len(), 0);
}

#[sqlx::test]
async fn las_fichas_de_hace_mas_de_una_hora_no_cuentan(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let (jacaranda, _) = clinic(&pool, "lucia@demo.example", "reception").await;
    let contacts = patients(&pool, jacaranda, MAX_RECORDS + 1).await;
    let (most, last) = contacts.split_at(MAX_RECORDS as usize);
    open(&app, &lucia, most).await;
    advance(&app, 3_601).await;
    open(&app, &lucia, last).await;
    assert_eq!(emails(&app).await.len(), 0);
}

#[sqlx::test]
async fn mas_de_quince_audios_en_una_hora_avisan(pool: PgPool) {
    let app = demo(&pool).await;
    let marcos = login(&app, "marcos").await;
    let lucia = login(&app, "lucia").await;
    let (jacaranda, _) = clinic(&pool, "lucia@demo.example", "reception").await;
    let contacts = patients(&pool, jacaranda, MAX_RECORDINGS + 1).await;
    let audios = recordings(&pool, &contacts).await;
    let (most, last) = audios.split_at(MAX_RECORDINGS as usize);
    // Quien no tiene permiso no llega a oír nada: sus intentos quedan anotados, pero no son escuchas.
    listen(&app, &lucia, &audios, StatusCode::FORBIDDEN).await;
    // Justo en el umbral no pasa nada, y volver a oír los mismos no suma.
    listen(&app, &marcos, most, StatusCode::OK).await;
    listen(&app, &marcos, most, StatusCode::OK).await;
    assert_eq!(emails(&app).await.len(), 0);

    listen(&app, &marcos, last, StatusCode::OK).await;
    listen(&app, &marcos, last, StatusCode::OK).await;
    let sent = emails(&app).await;
    assert_eq!(
        recipients(&sent),
        ["elena@demo.example", "marcos@demo.example"]
    );
    for email in &sent {
        assert_eq!(email["subject"], RECORDINGS);
        let body = email["body"].as_str().unwrap();
        assert!(body.starts_with(
            "Quién: Marcos Vidal\nQué: escuchó más de 15 audios distintos en 60 minutos.\n"
        ));
        assert!(body.contains("\nClínica: Clínica Jacaranda\n"));
    }
    assert_no_patient_data(&pool, &sent).await;
    let elena = login(&app, "elena").await;
    let seen = alerts_seen(&app, &elena).await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["alert"], "recordings");
}

#[sqlx::test]
async fn quien_supervisa_recibe_solo_lo_de_su_clinica(pool: PgPool) {
    let app = demo(&pool).await;
    let tomas = login(&app, "tomas").await;
    // Tomás supervisa una clínica y atiende en otra: abre fichas en las dos.
    let (supervised, supervised_name) = clinic(&pool, "tomas@demo.example", "supervisor").await;
    let (attended, attended_name) = clinic(&pool, "tomas@demo.example", "reception").await;
    open(
        &app,
        &tomas,
        &patients(&pool, supervised, MAX_RECORDS / 2).await,
    )
    .await;
    open(
        &app,
        &tomas,
        &patients(&pool, attended, MAX_RECORDS / 2).await,
    )
    .await;
    assert_eq!(emails(&app).await.len(), 0);
    open(&app, &tomas, &patients(&pool, attended, 1).await).await;

    let sent = emails(&app).await;
    // Marcos supervisa otras clínicas: no recibe nada.
    assert_eq!(
        recipients(&sent),
        ["elena@demo.example", "tomas@demo.example"]
    );
    let mut both = [supervised_name.as_str(), attended_name.as_str()];
    both.sort_unstable();
    assert!(
        body_for(&sent, "elena@demo.example")
            .contains(&format!("\nClínicas: {}\n", both.join(", ")))
    );
    let own = body_for(&sent, "tomas@demo.example");
    assert!(own.contains(&format!("\nClínica: {supervised_name}\n")));
    assert!(!own.contains(&attended_name));
    // En Actividad, una línea por clínica: cada cual ve las de las suyas.
    let elena = login(&app, "elena").await;
    assert_eq!(alerts_seen(&app, &elena).await.len(), 2);
    let seen = alerts_seen(&app, &tomas).await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["location"], supervised_name.as_str());
}

#[sqlx::test]
async fn una_empresa_no_recibe_los_avisos_de_otra(pool: PgPool) {
    let app = demo(&pool).await;
    // Jordan dirige la otra empresa, que trabaja en inglés.
    wrong_passwords(&app, &pool, "jordan@demo.example", WRONG_PASSWORDS).await;
    let sent = emails(&app).await;
    assert_eq!(recipients(&sent), ["jordan@demo.example"]);
    assert_eq!(sent[0]["subject"], "Many wrong passwords on one account");
    assert!(sent[0]["body"].as_str().unwrap().starts_with(
        "Account: Jordan Blake\nWhat: 5 wrong passwords in a row in under 15 minutes."
    ));
    assert!(
        sent[0]["body"].as_str().unwrap().contains(
            "\nWhen: Dec 16, 2026, 9:00 AM\nClinic: the account covers the whole company\n"
        )
    );

    wrong_passwords(&app, &pool, "lucia@demo.example", WRONG_PASSWORDS).await;
    let sent = emails(&app).await;
    assert_eq!(
        recipients(&sent),
        [
            "elena@demo.example",
            "jordan@demo.example",
            "marcos@demo.example"
        ]
    );
    // Cada aviso queda en la empresa de quien lo recibe.
    let crossed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM emails e WHERE NOT EXISTS (
             SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
             WHERE u.email = e.recipient AND m.organization_id = e.organization_id)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(crossed, 0);
    // Y en Actividad cada dirección ve solo los de su empresa.
    for (name, person) in [("elena", "Lucía Ferrer"), ("jordan", "Jordan Blake")] {
        let seen = alerts_seen(&app, &login(&app, name).await).await;
        assert_eq!(seen.len(), 1, "{name}");
        assert_eq!(seen[0]["person"], person);
    }
}

#[sqlx::test]
async fn el_informe_del_lunes_cuenta_los_avisos_de_la_semana(pool: PgPool) {
    let app = demo(&pool).await;
    wrong_passwords(&app, &pool, "lucia@demo.example", WRONG_PASSWORDS).await;
    // La cuenta de dirección vale para toda la empresa: su aviso no es de ninguna clínica.
    wrong_passwords(&app, &pool, "elena@demo.example", WRONG_PASSWORDS).await;
    for _ in 0..12 {
        advance(&app, 86_400).await;
    }
    let reports: Vec<Value> = emails(&app)
        .await
        .into_iter()
        .filter(|email| email["subject"] == "Informe semanal de Clínica Jacaranda")
        .collect();
    assert_eq!(reports.len(), 2);
    let first = reports[0]["body"].as_str().unwrap();
    assert!(first.starts_with("Semana del 14 dic 2026 al 20 dic 2026"));
    assert!(first.ends_with("\n\nAvisos por accesos fuera de lo normal: 1"));
    assert!(!first.contains("Lucía"));
    let second = reports[1]["body"].as_str().unwrap();
    assert!(second.ends_with("\n\nAvisos por accesos fuera de lo normal: 0"));
}
