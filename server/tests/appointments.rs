//! La agenda: quién la ve, qué se puede apuntar y cómo cambia una cita.

mod common;

use axum::{Router, http::StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use common::{demo, get, login, post, sample_demo, send};
use rc_connect::simulator::Scenario;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Clínica Jacaranda, donde trabaja Lucía.
const JACARANDA: &str = "00000000-0000-0001-0000-000000000001";
/// Clínica Cedro, donde trabaja Tomás y no Lucía.
const CEDRO: &str = "00000000-0000-0001-0000-000000000003";

/// La demo con la agenda encendida en esas clínicas, y su hora.
async fn agenda_on(pool: &PgPool, clinics: &[&str]) -> (Router, DateTime<Utc>) {
    let app = demo(pool).await;
    for clinic in clinics {
        sqlx::query(
            "INSERT INTO location_modules (location_id, module) VALUES ($1::uuid, 'appointments')",
        )
        .bind(clinic)
        .execute(pool)
        .await
        .unwrap();
    }
    let now = sqlx::query_scalar("SELECT now FROM demo_clock")
        .fetch_one(pool)
        .await
        .unwrap();
    (app, now)
}

async fn patient(pool: &PgPool, clinic: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM contacts WHERE location_id = $1::uuid ORDER BY name LIMIT 1")
        .bind(clinic)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn book(app: &Router, cookie: &str, clinic: &str, body: Value) -> (StatusCode, Value) {
    post(
        app,
        cookie,
        &format!("/api/clinics/{clinic}/appointments"),
        body,
    )
    .await
}

async fn put(app: &Router, cookie: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let (status, _, body) = send(app, cookie, "PUT", path, Some(body)).await;
    (status, body)
}

fn hours(now: DateTime<Utc>, hours: i64) -> String {
    (now + TimeDelta::hours(hours)).to_rfc3339()
}

/// El día de la clínica, como lo pide la pantalla.
fn day(at: DateTime<Utc>) -> String {
    at.with_timezone(&chrono_tz::America::Chicago)
        .date_naive()
        .to_string()
}

#[sqlx::test]
async fn una_cita_agendada_aparece_en_el_dia_y_en_la_semana_de_la_clinica(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let starts = hours(now, 24);
    let (status, saved) = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": starts, "minutes": 30, "provider": " Dra. Ruiz ", "reason": "Revisión" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment = &saved["appointment"];
    assert_eq!(
        (
            &appointment["provider"],
            &appointment["status"],
            &appointment["booked_by"],
            &appointment["minutes"]
        ),
        (
            &json!("Dra. Ruiz"),
            &json!("booked"),
            &json!("Lucía Ferrer"),
            &json!(30)
        )
    );
    assert_eq!(saved["conflicts"], json!([]));

    let tomorrow = day(now + TimeDelta::hours(24));
    for view in ["day", "week"] {
        let path = format!("/api/clinics/{JACARANDA}/appointments?view={view}&day={tomorrow}");
        let (status, agenda) = get(&app, &lucia, &path).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        assert_eq!(agenda["timezone"], "America/Chicago");
        assert_eq!(agenda["appointments"][0]["id"], appointment["id"], "{view}");
        assert_eq!(agenda["providers"], json!(["Dra. Ruiz"]));
    }
    // El día de hoy no la tiene.
    let path = format!(
        "/api/clinics/{JACARANDA}/appointments?view=day&day={}",
        day(now - TimeDelta::days(2))
    );
    assert_eq!(get(&app, &lucia, &path).await.1["appointments"], json!([]));
    // Ver la agenda queda en el registro, como las demás listas.
    let listed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM access_log WHERE kind = 'list' AND detail->>'list' = 'appointments'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(listed, 1);
}

#[sqlx::test]
async fn la_agenda_propone_una_hora_que_no_ha_pasado(pool: PgPool) {
    use chrono::Timelike;
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let suggested = |agenda: &Value| -> DateTime<Utc> {
        agenda["suggested_start"].as_str().unwrap().parse().unwrap()
    };
    // Mirando hoy o un día que ya pasó: un cuarto de hora que todavía no ha llegado.
    for asked in [day(now), day(now - TimeDelta::days(3))] {
        let path = format!("/api/clinics/{JACARANDA}/appointments?view=day&day={asked}");
        let start = suggested(&get(&app, &lucia, &path).await.1);
        assert!(start > now, "{asked}: {start}");
        assert_eq!((start.minute() % 15, start.second()), (0, 0), "{asked}");
    }
    // Mirando más adelante: no antes de ese día.
    let later = now + TimeDelta::days(9);
    for view in ["day", "week"] {
        let path = format!(
            "/api/clinics/{JACARANDA}/appointments?view={view}&day={}",
            day(later)
        );
        let agenda = get(&app, &lucia, &path).await.1;
        let from: DateTime<Utc> = agenda["from"].as_str().unwrap().parse().unwrap();
        let start = suggested(&agenda);
        assert!(start >= from.max(now), "{view}: {start}");
        assert_eq!(start.minute() % 15, 0, "{view}");
    }
}

#[sqlx::test]
async fn solo_ve_y_toca_la_agenda_quien_trabaja_en_esa_clinica(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA, CEDRO]).await;
    let ana = patient(&pool, JACARANDA).await;
    let lucia = login(&app, "lucia").await;
    let (_, saved) = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": hours(now, 2), "minutes": 30 }),
    )
    .await;
    let id = saved["appointment"]["id"].as_str().unwrap().to_owned();
    let path = format!(
        "/api/clinics/{JACARANDA}/appointments?view=week&day={}",
        day(now)
    );

    // Tomás es de otra clínica, Nadia es de marketing y Jordan es de otra empresa: para ellos no existe.
    for name in ["tomas", "nadia", "jordan"] {
        let cookie = login(&app, name).await;
        assert_eq!(
            get(&app, &cookie, &path).await.0,
            StatusCode::NOT_FOUND,
            "{name}"
        );
        let status_path = format!("/api/appointments/{id}/status");
        assert_eq!(
            put(
                &app,
                &cookie,
                &status_path,
                json!({ "status": "cancelled" })
            )
            .await
            .0,
            StatusCode::NOT_FOUND,
            "{name}"
        );
    }
    // Dirección ve todas las clínicas.
    let elena = login(&app, "elena").await;
    assert_eq!(
        get(&app, &elena, &path).await.1["appointments"][0]["id"],
        json!(id)
    );
    // Lucía no puede agendar en otra clínica, ni a un paciente de otra clínica en la suya.
    let other = patient(&pool, CEDRO).await;
    let body = json!({ "contact_id": other, "starts_at": hours(now, 2), "minutes": 30 });
    assert_eq!(
        book(&app, &lucia, CEDRO, body.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        book(&app, &lucia, JACARANDA, body).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn sin_la_agenda_encendida_la_clinica_no_tiene_citas(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let path = format!(
        "/api/clinics/{JACARANDA}/appointments?view=day&day={}",
        day(now)
    );
    assert_eq!(get(&app, &lucia, &path).await.0, StatusCode::NOT_FOUND);
    let body = json!({ "contact_id": ana, "starts_at": hours(now, 2), "minutes": 30 });
    assert_eq!(
        book(&app, &lucia, JACARANDA, body).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn avisa_si_pisa_otra_cita_del_mismo_medico_pero_la_guarda(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let at = |minutes: i64| (now + TimeDelta::hours(3) + TimeDelta::minutes(minutes)).to_rfc3339();
    let first = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": at(0), "minutes": 30, "provider": "Dra. Ruiz" }),
    )
    .await
    .1;
    let first_id = first["appointment"]["id"].clone();
    // Mismo médico, escrito de otra forma, quince minutos después.
    let (status, second) = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": at(15), "minutes": 30, "provider": "dra. ruiz" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(second["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(second["conflicts"][0]["id"], first_id);
    // Otro médico a la misma hora, o la misma justo al acabar: no pisa.
    // Es el mismo paciente a la misma hora: aquí se guarda sabiéndolo, que lo que se mira es el médico.
    let other = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": at(0), "minutes": 30, "provider": "Dr. Gil", "duplicate_ok": true }),
    )
    .await
    .1;
    assert_eq!(other["conflicts"], json!([]));
    let after = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": at(45), "minutes": 30, "provider": "Dra. Ruiz" }),
    )
    .await
    .1;
    assert_eq!(after["conflicts"], json!([]));
    // Sin médico no se compara con nadie.
    let nobody = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": at(0), "minutes": 30, "duplicate_ok": true }),
    )
    .await
    .1;
    assert_eq!(nobody["conflicts"], json!([]));
    // Una cancelada ya no ocupa el hueco.
    put(
        &app,
        &lucia,
        &format!("/api/appointments/{}/status", first_id.as_str().unwrap()),
        json!({ "status": "cancelled" }),
    )
    .await;
    let again = book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": at(0), "minutes": 15, "provider": "Dra. Ruiz", "duplicate_ok": true }),
    )
    .await
    .1;
    assert_eq!(again["conflicts"].as_array().unwrap().len(), 0);
}

#[sqlx::test]
async fn la_misma_cita_dos_veces_no_se_guarda_sin_decir_que_se_sabe(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let same = json!({ "contact_id": ana, "starts_at": hours(now, 3), "minutes": 30 });
    let (status, first) = book(&app, &lucia, JACARANDA, same.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    // El mismo paciente a la misma hora: se pregunta antes, aunque cambie la duración o el médico.
    let (status, body) = book(&app, &lucia, JACARANDA, same.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "ese paciente ya tiene una cita a esa hora");
    let other = json!({ "contact_id": ana, "starts_at": hours(now, 3), "minutes": 60, "provider": "Dra. Ruiz" });
    assert_eq!(
        book(&app, &lucia, JACARANDA, other).await.0,
        StatusCode::CONFLICT
    );
    let count = |pool: PgPool| async move {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM appointments WHERE contact_id = $1")
            .bind(ana)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let before = count(pool.clone()).await;
    // Diciendo que se sabe, se guarda.
    let mut known = same.clone();
    known["duplicate_ok"] = json!(true);
    assert_eq!(
        book(&app, &lucia, JACARANDA, known).await.0,
        StatusCode::CREATED
    );
    assert_eq!(count(pool.clone()).await, before + 1);
    // A otra hora no hay nada que preguntar.
    let later = json!({ "contact_id": ana, "starts_at": hours(now, 4), "minutes": 30 });
    assert_eq!(
        book(&app, &lucia, JACARANDA, later).await.0,
        StatusCode::CREATED
    );
    // Canceladas las dos de esa hora, el hueco vuelve a estar libre.
    let taken: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM appointments WHERE contact_id = $1 AND starts_at = $2 AND status = 'booked'",
    )
    .bind(ana)
    .bind(first["appointment"]["starts_at"].as_str().unwrap().parse::<DateTime<Utc>>().unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(taken.len(), 2);
    for id in taken {
        put(
            &app,
            &lucia,
            &format!("/api/appointments/{id}/status"),
            json!({ "status": "cancelled" }),
        )
        .await;
    }
    assert_eq!(
        book(&app, &lucia, JACARANDA, same).await.0,
        StatusCode::CREATED
    );
}

#[sqlx::test]
async fn una_cita_se_mueve_se_marca_y_deja_historial(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let (_, saved) = book(&app, &lucia, JACARANDA, json!({ "contact_id": ana, "starts_at": hours(now, 2), "minutes": 30, "reason": "Dolor de muela" })).await;
    let id = saved["appointment"]["id"].as_str().unwrap().to_owned();
    let path = format!("/api/appointments/{id}");
    let status_path = format!("{path}/status");

    // Todavía no es la hora: no se puede decir que vino.
    let (status, error) = put(&app, &lucia, &status_path, json!({ "status": "attended" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["error"], "todavía no es la hora de la cita");

    // Se pasa a una hora que ya pasó esta mañana, y entonces sí.
    let (status, moved) = put(&app, &lucia, &path, json!({ "starts_at": hours(now, -3), "minutes": 45, "provider": "Dr. Gil", "reason": "Dolor de muela" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (
            &moved["appointment"]["minutes"],
            &moved["appointment"]["provider"]
        ),
        (&json!(45), &json!("Dr. Gil"))
    );
    let (status, marked) = put(&app, &lucia, &status_path, json!({ "status": "attended" })).await;
    assert_eq!(
        (status, &marked["status"]),
        (StatusCode::OK, &json!("attended"))
    );

    // Ya vino: ni se cancela ni se mueve.
    assert_eq!(
        put(&app, &lucia, &status_path, json!({ "status": "cancelled" }))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, error) = put(
        &app,
        &lucia,
        &path,
        json!({ "starts_at": hours(now, 5), "minutes": 30 }),
    )
    .await;
    assert_eq!(
        (status, &error["error"]),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            &json!("solo se cambia una cita pendiente")
        )
    );

    // Cada cambio queda anotado con quién lo hizo, sin el motivo, que es del paciente.
    let history: Vec<(Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT user_id, detail FROM appointment_events WHERE appointment_id = $1::uuid ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let changes: Vec<_> = history
        .iter()
        .map(|(_, detail)| detail["change"].as_str().unwrap())
        .collect();
    assert_eq!(changes, ["booked", "changed", "status"]);
    assert!(history.iter().all(|(user, _)| user.is_some()));
    assert_eq!(history[1].1["provider"], true);
    assert_eq!(history[1].1["reason"], false);
    assert_eq!(
        (&history[2].1["from"], &history[2].1["to"]),
        (&json!("booked"), &json!("attended"))
    );
    let everything =
        serde_json::to_string(&history.iter().map(|(_, detail)| detail).collect::<Vec<_>>())
            .unwrap();
    assert!(!everything.contains("muela"), "{everything}");
}

#[sqlx::test]
async fn lo_que_no_cabe_en_las_reglas_no_se_guarda(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    for (starts, minutes) in [
        (hours(now, 2), 7),
        (hours(now, 2), 0),
        (hours(now, -30), 30),
        (hours(now, 24 * 400), 30),
    ] {
        let body = json!({ "contact_id": ana, "starts_at": starts, "minutes": minutes });
        assert_eq!(
            book(&app, &lucia, JACARANDA, body).await.0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{starts} {minutes}"
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM appointments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

/// Una llamada perdida de la demo, con su tarea en la bandeja, de un paciente conocido.
/// Devuelve la llamada, su clínica y su paciente, con la agenda de esa clínica encendida o no.
async fn missed_call(pool: &PgPool, app: &Router, agenda: bool) -> (String, String, Uuid) {
    let (status, call) = post(
        app,
        "",
        "/api/demo/calls",
        json!({ "scenario": Scenario::NoAnswer }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let call_id = call["id"].as_str().unwrap().to_owned();
    let clinic: Uuid = sqlx::query_scalar("SELECT location_id FROM calls WHERE id = $1::uuid")
        .bind(&call_id)
        .fetch_one(pool)
        .await
        .unwrap();
    let patient = patient(pool, &clinic.to_string()).await;
    sqlx::query("UPDATE calls SET contact_id = $2 WHERE id = $1::uuid")
        .bind(&call_id)
        .bind(patient)
        .execute(pool)
        .await
        .unwrap();
    if agenda {
        sqlx::query(
            "INSERT INTO location_modules (location_id, module) VALUES ($1, 'appointments')",
        )
        .bind(clinic)
        .execute(pool)
        .await
        .unwrap();
    }
    (call_id, clinic.to_string(), patient)
}

async fn tags(pool: &PgPool, call_id: &str) -> Vec<(String, Option<String>)> {
    sqlx::query_as(
        "SELECT g.tag, u.name FROM call_tags g LEFT JOIN users u ON u.id = g.user_id
         WHERE g.call_id = $1::uuid ORDER BY g.tag",
    )
    .bind(call_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn agendar_desde_una_llamada_la_marca_y_resuelve_su_tarea(pool: PgPool) {
    let app = demo(&pool).await;
    let (call_id, clinic, patient) = missed_call(&pool, &app, true).await;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now FROM demo_clock")
        .fetch_one(&pool)
        .await
        .unwrap();
    let lucia = login(&app, "lucia").await;
    let task = format!("/api/tasks/{call_id}");
    assert_eq!(get(&app, &lucia, &task).await.1["status"], "open");

    let body = json!({ "contact_id": patient, "starts_at": hours(now, 26), "minutes": 45, "provider": "Dra. Ruiz", "call_id": call_id });
    let (status, saved) = book(&app, &lucia, &clinic, body).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(saved["appointment"]["call_id"], json!(call_id));
    assert_eq!(
        tags(&pool, &call_id).await,
        [(
            "appointment_booked".to_owned(),
            Some("Lucía Ferrer".to_owned())
        )]
    );
    // La tarea queda resuelta como cita, con la hora de la cita y quién la agendó.
    let (_, task) = get(&app, &lucia, &task).await;
    assert_eq!(task["status"], "booked");
    assert_eq!(
        task["appointment_at"]
            .as_str()
            .unwrap()
            .parse::<DateTime<Utc>>()
            .unwrap(),
        now + TimeDelta::hours(26)
    );
    let last = task["history"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&last["change"]["action"], &last["person"]),
        (&json!("book"), &json!("Lucía Ferrer"))
    );

    // Si después se cancela, la llamada sigue contando como agendada: ese día sí se agendó.
    let id = saved["appointment"]["id"].as_str().unwrap();
    let (status, _) = put(
        &app,
        &lucia,
        &format!("/api/appointments/{id}/status"),
        json!({ "status": "cancelled" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tags(&pool, &call_id).await.len(), 1);
}

#[sqlx::test]
async fn no_se_une_una_cita_a_una_llamada_de_otra_clinica(pool: PgPool) {
    let app = demo(&pool).await;
    let (call_id, clinic, _) = missed_call(&pool, &app, true).await;
    let (_, now) = agenda_on(&pool, &[CEDRO]).await;
    let other = patient(&pool, CEDRO).await;
    let elena = login(&app, "elena").await;
    assert_ne!(clinic, CEDRO);
    let body = json!({ "contact_id": other, "starts_at": hours(now, 2), "minutes": 30, "call_id": call_id });
    assert_eq!(
        book(&app, &elena, CEDRO, body).await.0,
        StatusCode::NOT_FOUND
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM appointments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert!(tags(&pool, &call_id).await.is_empty());
}

#[sqlx::test]
async fn guardar_cita_en_la_bandeja_la_lleva_a_la_agenda_si_la_clinica_la_usa(pool: PgPool) {
    let app = demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now FROM demo_clock")
        .fetch_one(&pool)
        .await
        .unwrap();
    let book_in_inbox = |call_id: String| {
        let app = app.clone();
        let lucia = lucia.clone();
        async move {
            let task = format!("/api/tasks/{call_id}/actions");
            assert_eq!(
                post(&app, &lucia, &task, json!({ "action": "claim" }))
                    .await
                    .0,
                StatusCode::OK
            );
            let at = hours(now, 30);
            let (status, task) =
                post(&app, &lucia, &task, json!({ "action": "book", "at": at })).await;
            assert_eq!(
                (status, &task["status"]),
                (StatusCode::OK, &json!("booked"))
            );
        }
    };

    // Sin agenda, la cita se queda solo en la tarea, como antes.
    let (without, _, _) = missed_call(&pool, &app, false).await;
    book_in_inbox(without.clone()).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM appointments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);

    // Con agenda, pasa a ella unida a la llamada, con la duración de siempre y sin médico.
    let (with, clinic, patient) = missed_call(&pool, &app, true).await;
    book_in_inbox(with.clone()).await;
    let path = format!(
        "/api/clinics/{clinic}/appointments?view=week&day={}",
        day(now + TimeDelta::hours(30))
    );
    let (_, agenda) = get(&app, &lucia, &path).await;
    let appointments = agenda["appointments"].as_array().unwrap();
    assert_eq!(appointments.len(), 1);
    let appointment = &appointments[0];
    assert_eq!(
        (
            &appointment["call_id"],
            &appointment["contact_id"],
            &appointment["minutes"],
            &appointment["provider"],
            &appointment["booked_by"]
        ),
        (
            &json!(with),
            &json!(patient),
            &json!(30),
            &json!(""),
            &json!("Lucía Ferrer")
        )
    );
    assert_eq!(tags(&pool, &with).await.len(), 1);
}

#[sqlx::test]
async fn cada_persona_ve_solo_sus_clinicas_con_agenda(pool: PgPool) {
    let (app, _) = agenda_on(&pool, &[JACARANDA, CEDRO]).await;
    let names = |list: Value| {
        list.as_array()
            .unwrap()
            .iter()
            .map(|clinic| clinic["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let lucia = login(&app, "lucia").await;
    assert_eq!(
        names(get(&app, &lucia, "/api/appointment-clinics").await.1),
        ["Clínica Jacaranda"]
    );
    let elena = login(&app, "elena").await;
    assert_eq!(
        names(get(&app, &elena, "/api/appointment-clinics").await.1),
        ["Clínica Cedro", "Clínica Jacaranda"]
    );
    let nadia = login(&app, "nadia").await;
    assert_eq!(
        get(&app, &nadia, "/api/appointment-clinics").await.0,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test]
async fn la_llamada_en_curso_se_encuentra_por_su_numero_de_centralita(pool: PgPool) {
    let app = demo(&pool).await;
    let (call_id, clinic, patient) = missed_call(&pool, &app, true).await;
    sqlx::query(
        "INSERT INTO voice_calls (call_id, voice_id, dialed, shift, caller)
         VALUES ($1::uuid, '1766000000.42', '+17135550201', interval '0', '+17135550142')
         ON CONFLICT (call_id) DO UPDATE SET voice_id = excluded.voice_id",
    )
    .bind(&call_id)
    .execute(&pool)
    .await
    .unwrap();
    let elena = login(&app, "elena").await;
    let (status, live) = get(&app, &elena, "/api/voice-calls/1766000000.42").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(live["call_id"], call_id);
    assert_eq!(live["location_id"], clinic);
    assert_eq!(live["contact_id"], patient.to_string());
    assert_eq!(live["agenda"], true);
    assert_eq!(live["next_appointment_at"], Value::Null);
    // Las listas también dicen si su clínica usa la agenda, para ofrecer agendar desde ellas.
    let (_, calls) = get(&app, &elena, "/api/calls").await;
    let call = calls
        .as_array()
        .unwrap()
        .iter()
        .find(|call| call["id"] == call_id)
        .unwrap();
    assert_eq!(
        (call["agenda"].as_bool(), call["location_id"].as_str()),
        (Some(true), Some(clinic.as_str()))
    );
    let (_, contacts) = get(&app, &elena, "/api/contacts").await;
    let contact = contacts
        .as_array()
        .unwrap()
        .iter()
        .find(|contact| contact["id"] == patient.to_string())
        .unwrap();
    assert_eq!(contact["agenda"], true);
    // De otra empresa, o con un número que la centralita aún no ha anotado, no hay nada: se responde
    // vacío y sin error, porque el teléfono pregunta en cuanto suena.
    let jordan = login(&app, "jordan").await;
    assert_eq!(
        get(&app, &jordan, "/api/voice-calls/1766000000.42").await,
        (StatusCode::OK, Value::Null)
    );
    assert_eq!(
        get(&app, &elena, "/api/voice-calls/0.0").await,
        (StatusCode::OK, Value::Null)
    );
}

#[sqlx::test]
async fn quien_no_vino_sale_en_la_lista_hasta_que_tiene_otra_cita(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA, CEDRO]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let other: Uuid = sqlx::query_scalar(
        "SELECT id FROM contacts WHERE location_id = $1::uuid ORDER BY name OFFSET 1 LIMIT 1",
    )
    .bind(JACARANDA)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Ana faltó dos veces: sale una, con la última.
    for (patient, status, at) in [
        (ana, "missed", -6),
        (ana, "missed", -3),
        (other, "attended", -3),
    ] {
        let (_, saved) = book(
            &app,
            &lucia,
            JACARANDA,
            json!({ "contact_id": patient, "starts_at": hours(now, at), "minutes": 30 }),
        )
        .await;
        let path = format!(
            "/api/appointments/{}/status",
            saved["appointment"]["id"].as_str().unwrap()
        );
        assert_eq!(
            put(&app, &lucia, &path, json!({ "status": status }))
                .await
                .0,
            StatusCode::OK
        );
    }
    let path = format!("/api/clinics/{JACARANDA}/appointments/missed");
    let (status, missed) = get(&app, &lucia, &path).await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<_> = missed
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["contact_id"].clone())
        .collect();
    assert_eq!(ids, [json!(ana)]);
    assert_eq!(missed[0]["status"], "missed");
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(missed[0]["starts_at"].as_str().unwrap()).unwrap(),
        now + TimeDelta::hours(-3)
    );

    // Ni otra clínica ni marketing la ven.
    for person in ["tomas", "nadia"] {
        let cookie = login(&app, person).await;
        assert_eq!(
            get(&app, &cookie, &path).await.0,
            StatusCode::NOT_FOUND,
            "{person}"
        );
    }

    // Con otra cita agendada ya no hace falta llamarla.
    book(
        &app,
        &lucia,
        JACARANDA,
        json!({ "contact_id": ana, "starts_at": hours(now, 24), "minutes": 30 }),
    )
    .await;
    assert_eq!(get(&app, &lucia, &path).await.1, json!([]));
}

#[sqlx::test]
async fn lo_que_se_hace_con_una_cita_sale_en_actividad_y_en_la_ficha(pool: PgPool) {
    let (app, now) = agenda_on(&pool, &[JACARANDA]).await;
    let lucia = login(&app, "lucia").await;
    let ana = patient(&pool, JACARANDA).await;
    let (_, saved) = book(&app, &lucia, JACARANDA, json!({ "contact_id": ana, "starts_at": hours(now, 24), "minutes": 30, "reason": "Dolor de rodilla" })).await;
    let id = saved["appointment"]["id"].as_str().unwrap().to_owned();
    let path = format!("/api/appointments/{id}");
    put(&app, &lucia, &path, json!({ "starts_at": hours(now, 48), "minutes": 30, "provider": "Dr. Gil", "reason": "Dolor de rodilla" })).await;
    put(
        &app,
        &lucia,
        &format!("{path}/status"),
        json!({ "status": "cancelled" }),
    )
    .await;

    // Quien supervisa la clínica lo ve en Actividad, con lo último arriba y quién lo hizo.
    let marcos = login(&app, "marcos").await;
    let (status, activity) = get(&app, &marcos, "/api/activity?kind=appointment").await;
    assert_eq!(status, StatusCode::OK);
    let entries = activity["entries"].as_array().unwrap();
    let changes: Vec<_> = entries
        .iter()
        .map(|entry| {
            (
                entry["change"]["change"].as_str().unwrap(),
                entry["person"].as_str().unwrap(),
                entry["contact"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("status", "Lucía Ferrer", "Ana Ejemplo"),
            ("changed", "Lucía Ferrer", "Ana Ejemplo"),
            ("booked", "Lucía Ferrer", "Ana Ejemplo"),
        ]
    );
    assert_eq!(entries[0]["change"]["to"], "cancelled");
    assert_eq!(
        (
            &entries[1]["change"]["provider"],
            &entries[1]["change"]["reason"]
        ),
        (&json!(true), &json!(false))
    );
    assert_eq!(entries[2]["change"]["call_id"], Value::Null);
    // El motivo es del paciente: no sale ni en Actividad ni en la ficha.
    assert!(!activity.to_string().contains("rodilla"));

    let (status, events) = get(&app, &lucia, &format!("/api/contacts/{ana}/events")).await;
    assert_eq!(status, StatusCode::OK);
    let booked = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "appointment" && event["person"] == "Lucía Ferrer")
        .count();
    assert_eq!(booked, 3);
    assert!(!events.to_string().contains("rodilla"));

    // Tomás supervisa otra clínica y Nadia es de marketing: no lo ven.
    let tomas = login(&app, "tomas").await;
    let (_, other) = get(&app, &tomas, "/api/activity?kind=appointment").await;
    assert_eq!(other["entries"], json!([]));
    let nadia = login(&app, "nadia").await;
    assert_eq!(
        get(&app, &nadia, "/api/activity").await.0,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test]
async fn la_demo_trae_una_semana_de_citas_en_jacaranda(pool: PgPool) {
    let app = sample_demo(&pool).await;
    let lucia = login(&app, "lucia").await;
    let path = format!("/api/clinics/{JACARANDA}/appointments?view=week&day=2026-12-16");
    let (status, week) = get(&app, &lucia, &path).await;
    assert_eq!(status, StatusCode::OK);
    let mut statuses: Vec<_> = week["appointments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|appointment| appointment["status"].as_str().unwrap())
        .collect();
    statuses.sort_unstable();
    assert_eq!(
        statuses,
        [
            "attended",
            "booked",
            "booked",
            "booked",
            "cancelled",
            "missed"
        ]
    );
    assert_eq!(week["providers"], json!(["Dr. Muestra", "Dra. Ejemplo"]));

    // Quien no vino sale en su lista, para darle otra.
    let (_, missed) = get(
        &app,
        &lucia,
        &format!("/api/clinics/{JACARANDA}/appointments/missed"),
    )
    .await;
    let names: Vec<_> = missed
        .as_array()
        .unwrap()
        .iter()
        .map(|appointment| appointment["contact"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Luis Muestra"]);

    // Cada paso tiene quién lo hizo, y solo esa clínica tiene la agenda.
    let elena = login(&app, "elena").await;
    let (_, activity) = get(&app, &elena, "/api/activity?kind=appointment").await;
    let entries = activity["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 10);
    assert!(entries.iter().all(|entry| entry["person"].is_string()));
    let (_, clinics) = get(&app, &elena, "/api/appointment-clinics").await;
    let clinics: Vec<_> = clinics
        .as_array()
        .unwrap()
        .iter()
        .map(|clinic| clinic["name"].as_str().unwrap())
        .collect();
    assert_eq!(clinics, ["Clínica Jacaranda"]);
}
