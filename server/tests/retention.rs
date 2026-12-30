//! Cuánto se guardan las llamadas y los mensajes: apagado de fábrica, qué se borra y qué no se borra nunca.

mod common;

use axum::{Router, http::StatusCode};
use common::{demo, get, login, post, sample_demo, send};
use rc_connect::{
    audio::{AudioKey, Store},
    retention::purge_due,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Una llamada de Ana, terminada hace ese tiempo de verdad.
async fn call(app: &Router, pool: &PgPool, scenario: &str, ago: &str) -> Uuid {
    let body = json!({ "scenario": scenario, "number": null });
    let (status, call) = post(app, "", "/api/demo/calls", body).await;
    assert_eq!(status, StatusCode::OK);
    let id = call["id"].as_str().unwrap().parse().unwrap();
    age(pool, id, ago).await;
    id
}

async fn age(pool: &PgPool, call: Uuid, ago: &str) {
    sqlx::query(
        "UPDATE calls SET started_at = now() - $2::interval - interval '1 minute', ended_at = now() - $2::interval
         WHERE id = $1",
    )
    .bind(call)
    .bind(ago)
    .execute(pool)
    .await
    .unwrap();
}

/// La cierra como si ya se hubiera atendido.
async fn close(pool: &PgPool, call: Uuid) {
    sqlx::query("UPDATE tasks SET status = 'dismissed', closed_at = opened_at WHERE call_id = $1")
        .bind(call)
        .execute(pool)
        .await
        .unwrap();
}

async fn voice(pool: &PgPool, call: Uuid, voice_id: &str, shift: &str) {
    sqlx::query(
        "INSERT INTO voice_calls (call_id, voice_id, dialed, shift) VALUES ($1, $2, '8001', $3::interval)",
    )
    .bind(call)
    .bind(voice_id)
    .bind(shift)
    .execute(pool)
    .await
    .unwrap();
}

/// Una llamada hecha desde la clínica de esa persona, terminada hace ese tiempo.
async fn outbound(pool: &PgPool, voice_id: &str, email: &str, ago: &str) {
    sqlx::query(
        "INSERT INTO outbound_calls (voice_id, organization_id, location_id, user_id, phone, shift, started_at, ended_at)
         SELECT $1, l.organization_id, l.id, u.id, '+17135550100', '0',
                now() - $3::interval - interval '1 minute', now() - $3::interval
         FROM users u JOIN memberships m ON m.user_id = u.id
         JOIN locations l ON l.organization_id = m.organization_id AND l.id = COALESCE(m.location_id, l.id)
         WHERE u.email = $2 ORDER BY l.id LIMIT 1",
    )
    .bind(voice_id)
    .bind(email)
    .bind(ago)
    .execute(pool)
    .await
    .unwrap();
}

/// Un mensaje de un paciente de esa empresa, de hace ese tiempo.
async fn text(pool: &PgPool, organization: Uuid, body: &str, ago: &str) {
    sqlx::query(
        "INSERT INTO messages (organization_id, location_id, contact_id, body, at, status)
         SELECT organization_id, location_id, id, $2, now() - $3::interval, 'received'
         FROM contacts WHERE organization_id = $1 ORDER BY id LIMIT 1",
    )
    .bind(organization)
    .bind(body)
    .bind(ago)
    .execute(pool)
    .await
    .unwrap();
}

async fn organization(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar(
        "SELECT m.organization_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = $1 LIMIT 1",
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn mine(pool: &PgPool) -> Uuid {
    organization(pool, "elena@demo.example").await
}

async fn set(app: &Router, cookie: &str, id: Uuid, calls: Value, texts: Value) -> StatusCode {
    let body = json!({ "calls_years": calls, "texts_years": texts });
    let path = format!("/api/retention/{id}");
    send(app, cookie, "PUT", &path, Some(body)).await.0
}

/// Llega la madrugada siguiente.
async fn next_night(pool: &PgPool) {
    sqlx::query("UPDATE organizations SET purged_on = purged_on - 1")
        .execute(pool)
        .await
        .unwrap();
    purge_due(pool).await.unwrap();
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn exists(pool: &PgPool, call: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM calls WHERE id = $1)")
        .bind(call)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn de_fabrica_no_se_borra_nada(pool: PgPool) {
    let app = demo(&pool).await;
    let old = call(&app, &pool, "answered", "20 years").await;
    text(&pool, mine(&pool).await, "Hola", "20 years").await;
    outbound(&pool, "s.1", "lucia@demo.example", "20 years").await;
    purge_due(&pool).await.unwrap();
    assert!(exists(&pool, old).await);
    assert_eq!(count(&pool, "messages").await, 1);
    assert_eq!(count(&pool, "outbound_calls").await, 1);

    let elena = login(&app, "elena").await;
    let (status, list) = get(&app, &elena, "/api/retention").await;
    assert_eq!(status, StatusCode::OK);
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (&list[0]["calls_years"], &list[0]["texts_years"]),
        (&Value::Null, &Value::Null)
    );
    // Una clínica o una empresa nueva también empieza así.
    let set: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations WHERE num_nonnulls(keep_calls_years, keep_texts_years) > 0")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(set, 0);
}

#[sqlx::test]
async fn se_borra_lo_que_pasa_del_plazo_y_ni_un_minuto_antes(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    let kept = call(&app, &pool, "answered", "1 year -1 minute").await;
    let gone = call(&app, &pool, "answered", "1 year 1 second").await;
    outbound(&pool, "s.1", "lucia@demo.example", "1 year -1 minute").await;
    outbound(&pool, "s.2", "lucia@demo.example", "1 year 1 second").await;
    text(&pool, organization, "Se queda", "2 years -1 minute").await;
    text(&pool, organization, "Se va", "2 years 1 second").await;

    let elena = login(&app, "elena").await;
    let path = format!("/api/retention/{organization}/preview?calls_years=1&texts_years=2");
    assert_eq!(
        get(&app, &elena, &path).await,
        (StatusCode::OK, json!({ "calls": 2, "texts": 1 }))
    );
    // Cada plazo cuenta por su lado.
    let path = format!("/api/retention/{organization}/preview?texts_years=1");
    assert_eq!(
        get(&app, &elena, &path).await.1,
        json!({ "calls": 0, "texts": 2 })
    );

    assert_eq!(
        set(&app, &elena, organization, json!(1), json!(2)).await,
        StatusCode::NO_CONTENT
    );
    // Guardar no borra en el momento: hay hasta la madrugada para echarse atrás.
    purge_due(&pool).await.unwrap();
    assert!(exists(&pool, gone).await);

    next_night(&pool).await;
    assert!(exists(&pool, kept).await);
    assert!(!exists(&pool, gone).await);
    let left: Vec<String> = sqlx::query_scalar("SELECT voice_id FROM outbound_calls")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, ["s.1"]);
    let left: Vec<String> = sqlx::query_scalar("SELECT body FROM messages")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, ["Se queda"]);

    // Una vez al día: lo que caduque después espera a la madrugada siguiente.
    age(&pool, kept, "2 years").await;
    purge_due(&pool).await.unwrap();
    assert!(exists(&pool, kept).await);
    // Quitar el plazo deja de borrar.
    set(&app, &elena, organization, Value::Null, Value::Null).await;
    next_night(&pool).await;
    assert!(exists(&pool, kept).await);
}

#[sqlx::test]
async fn el_plazo_cuenta_con_la_hora_de_verdad(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    // El reloj de la demo iba tres años atrasado: la llamada es de hoy.
    let today = call(&app, &pool, "answered", "3 years").await;
    voice(&pool, today, "h.1", "-3 years").await;
    // Y aquí iba tres años adelantado: parece de hoy y es vieja.
    let old = call(&app, &pool, "answered", "0").await;
    voice(&pool, old, "h.2", "3 years").await;
    // Un mensaje de la demo guarda la diferencia.
    let step = json!({ "seconds": 86_400 });
    post(&app, "", "/api/demo/clock/advance", step).await;
    let hello = json!({ "body": "Hola" });
    post(&app, "", "/api/demo/texts", hello).await;
    let real: bool =
        sqlx::query_scalar("SELECT abs(EXTRACT(epoch FROM at - shift - now())) < 60 FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(real);

    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    // Adelantar el reloj de la demo no caduca nada.
    sqlx::query("UPDATE demo_clock SET now = now + interval '10 years'")
        .execute(&pool)
        .await
        .unwrap();
    next_night(&pool).await;
    assert!(exists(&pool, today).await);
    assert!(!exists(&pool, old).await);
    assert_eq!(count(&pool, "messages").await, 1);
}

#[sqlx::test]
async fn lo_que_cuelga_de_la_llamada_se_va_con_ella_y_lo_demas_no_se_toca(pool: PgPool) {
    let app = sample_demo(&pool).await;
    let organization = mine(&pool).await;
    let lucia = login(&app, "lucia").await;
    let gone = call(&app, &pool, "answered", "1 day").await;
    let tags = json!({ "tags": ["appointment_requested"] });
    let path = format!("/api/calls/{gone}/tags");
    assert_eq!(
        send(&app, &lucia, "PUT", &path, Some(tags)).await.0,
        StatusCode::NO_CONTENT
    );
    let contact: Uuid = sqlx::query_scalar("SELECT contact_id FROM calls WHERE id = $1")
        .bind(gone)
        .fetch_one(&pool)
        .await
        .unwrap();
    get(&app, &lucia, &format!("/api/contacts/{contact}/events")).await;
    age(&pool, gone, "8 years").await;
    voice(&pool, gone, "c.1", "0").await;
    for sql in [
        "INSERT INTO call_answers (call_id, leg, user_id)
         SELECT k.id, 1, u.id FROM calls k, users u WHERE u.email = 'lucia@demo.example' AND k.ended_at < now() - interval '7 years'",
        "INSERT INTO recording_access (call_id, user_id, allowed, organization_id, location_id, contact_id)
         SELECT k.id, u.id, true, k.organization_id, k.location_id, k.contact_id
         FROM calls k, users u WHERE u.email = 'elena@demo.example' AND k.ended_at < now() - interval '7 years'",
        "INSERT INTO appointments (id, organization_id, location_id, contact_id, call_id, starts_at, minutes, booked_at)
         SELECT gen_random_uuid(), organization_id, location_id, contact_id, id, ended_at + interval '1 day', 30, ended_at
         FROM calls WHERE ended_at < now() - interval '7 years'",
        "INSERT INTO payments (organization_id, location_id, contact_id, amount_cents, paid_at)
         SELECT organization_id, location_id, contact_id, 5000, ended_at FROM calls WHERE ended_at < now() - interval '7 years'",
        "INSERT INTO faxes (id, organization_id, location_id, contact_id, incoming, number, status, at, sealed)
         SELECT gen_random_uuid(), organization_id, location_id, contact_id, true, '+17135550100', 'received', ended_at, ''
         FROM calls WHERE ended_at < now() - interval '7 years'",
        "INSERT INTO settings_changes (organization_id, location_id, user_id, at, before, after, changed)
         SELECT k.organization_id, k.location_id, u.id, k.ended_at, '{}', '{}', '[\"hours\"]'
         FROM calls k, users u WHERE u.email = 'elena@demo.example' AND k.ended_at < now() - interval '7 years'",
    ] {
        let done = sqlx::query(sql).execute(&pool).await.unwrap();
        assert_eq!(done.rows_affected(), 1, "{sql}");
    }
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    const NEVER: [&str; 11] = [
        "contacts",
        "appointments",
        "appointment_events",
        "payments",
        "faxes",
        "recording_access",
        "access_log",
        "settings_changes",
        "access_alerts",
        "emergency_calls",
        "users",
    ];
    let mut before = Vec::new();
    for table in NEVER {
        before.push(count(&pool, table).await);
    }
    next_night(&pool).await;
    assert!(!exists(&pool, gone).await);
    for table in [
        "call_events",
        "call_tags",
        "call_answers",
        "voice_calls",
        "tasks",
    ] {
        let sql = format!("{table} WHERE call_id = '{gone}'");
        assert_eq!(count(&pool, &sql).await, 0, "{table}");
    }
    for (table, before) in NEVER.into_iter().zip(before) {
        assert_eq!(count(&pool, table).await, before, "{table}");
    }
    // La cita sigue contando como salida de una llamada.
    let from_call: bool = sqlx::query_scalar(
        "SELECT call_deleted AND call_id IS NULL FROM appointments WHERE starts_at < now() - interval '7 years'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(from_call);
    // Y quién escuchó su audio sigue en Actividad, con el paciente.
    let (_, heard) = get(&app, &elena, "/api/activity?kind=listen").await;
    assert!(heard["entries"][0]["contact"].is_string(), "{heard}");
}

#[sqlx::test]
async fn una_llamada_por_devolver_no_se_borra_ni_las_que_se_unieron_a_ella(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    // La primera queda unida a la última, que está por devolver.
    let first = call(&app, &pool, "no_answer", "0").await;
    let last = call(&app, &pool, "busy", "0").await;
    let joined = sqlx::query(
        "UPDATE tasks SET status = 'joined', closed_at = opened_at, part_of = $2 WHERE call_id = $1",
    )
    .bind(first)
    .bind(last)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(joined.rows_affected(), 1);
    for id in [first, last] {
        age(&pool, id, "8 years").await;
    }
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), Value::Null).await;
    next_night(&pool).await;
    assert!(exists(&pool, first).await && exists(&pool, last).await);

    // Cerrada, pero una de las dos sigue dentro del plazo: tampoco.
    sqlx::query(
        "UPDATE tasks SET status = 'dismissed', closed_at = opened_at WHERE status = 'open'",
    )
    .execute(&pool)
    .await
    .unwrap();
    for recent in [first, last] {
        age(&pool, recent, "1 day").await;
        next_night(&pool).await;
        assert!(exists(&pool, first).await && exists(&pool, last).await);
        age(&pool, recent, "8 years").await;
    }
    next_night(&pool).await;
    assert_eq!(count(&pool, "calls").await, 0);
}

#[sqlx::test]
async fn las_llamadas_al_911_no_se_borran(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    let emergency = call(&app, &pool, "answered", "8 years").await;
    voice(&pool, emergency, "e.1", "0").await;
    outbound(&pool, "e.2", "lucia@demo.example", "8 years").await;
    let ordinary = call(&app, &pool, "answered", "8 years").await;
    sqlx::query(
        "INSERT INTO emergency_calls (voice_id, organization_id, location_id, extension, at)
         SELECT v, k.organization_id, k.location_id, '101', k.started_at
         FROM calls k, unnest(ARRAY['e.1', 'e.2']) AS v WHERE k.id = $1",
    )
    .bind(emergency)
    .execute(&pool)
    .await
    .unwrap();
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    next_night(&pool).await;
    assert!(exists(&pool, emergency).await);
    assert!(!exists(&pool, ordinary).await);
    assert_eq!(count(&pool, "outbound_calls").await, 1);
    assert_eq!(count(&pool, "emergency_calls").await, 2);
}

#[sqlx::test]
async fn una_llamada_en_curso_no_se_borra(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    let ongoing = call(&app, &pool, "answered", "8 years").await;
    sqlx::query("UPDATE calls SET ended_at = NULL")
        .execute(&pool)
        .await
        .unwrap();
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    next_night(&pool).await;
    assert!(exists(&pool, ongoing).await);
}

#[sqlx::test]
async fn quien_pidio_no_recibir_mensajes_sigue_sin_recibirlos(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    post(&app, "", "/api/demo/texts", json!({ "body": "STOP" })).await;
    let contact: Uuid = sqlx::query_scalar("SELECT contact_id FROM messages LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE messages SET at = at - interval '8 years'")
        .execute(&pool)
        .await
        .unwrap();
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    next_night(&pool).await;
    assert_eq!(count(&pool, "messages").await, 0);

    let lucia = login(&app, "lucia").await;
    let path = format!("/api/contacts/{contact}/messages");
    let (status, _) = post(&app, &lucia, &path, json!({ "body": "Hola" })).await;
    assert!(status.is_client_error(), "{status}");
    assert_eq!(count(&pool, "messages").await, 0);
}

#[sqlx::test]
async fn el_plazo_de_una_empresa_no_toca_a_otra(pool: PgPool) {
    let app = demo(&pool).await;
    let ours = mine(&pool).await;
    let theirs = organization(&pool, "jordan@demo.example").await;
    assert_ne!(ours, theirs);
    call(&app, &pool, "answered", "8 years").await;
    for organization in [ours, theirs] {
        text(&pool, organization, "Hola", "8 years").await;
    }
    outbound(&pool, "o.1", "lucia@demo.example", "8 years").await;
    outbound(&pool, "o.2", "jordan@demo.example", "8 years").await;
    let jordan = login(&app, "jordan").await;
    set(&app, &jordan, theirs, json!(1), json!(1)).await;
    next_night(&pool).await;
    assert_eq!(count(&pool, "calls").await, 1);
    for table in ["messages", "outbound_calls"] {
        let left: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT organization_id FROM {table}"
        )))
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(left, [ours], "{table}");
    }
    let elena = login(&app, "elena").await;
    let (_, activity) = get(&app, &elena, "/api/activity?kind=purge").await;
    assert_eq!(activity["entries"], json!([]));
}

#[sqlx::test]
async fn solo_direccion_elige_el_plazo_y_queda_anotado(pool: PgPool) {
    let app = demo(&pool).await;
    let ours = mine(&pool).await;
    let theirs = organization(&pool, "jordan@demo.example").await;
    let preview = format!("/api/retention/{ours}/preview?calls_years=1");
    for name in ["marcos", "lucia", "nadia", "jordan"] {
        let cookie = login(&app, name).await;
        assert_eq!(
            set(&app, &cookie, ours, json!(1), json!(1)).await,
            StatusCode::FORBIDDEN,
            "{name}"
        );
        assert_eq!(
            get(&app, &cookie, &preview).await.0,
            StatusCode::FORBIDDEN,
            "{name}"
        );
    }
    assert_eq!(
        set(&app, "", ours, json!(1), json!(1)).await,
        StatusCode::UNAUTHORIZED
    );
    let lucia = login(&app, "lucia").await;
    assert_eq!(
        get(&app, &lucia, "/api/retention").await.0,
        StatusCode::FORBIDDEN
    );

    let elena = login(&app, "elena").await;
    assert_eq!(
        set(&app, &elena, theirs, json!(1), json!(1)).await,
        StatusCode::FORBIDDEN
    );
    for years in [0, 4, 6, 10, -1] {
        assert_eq!(
            set(&app, &elena, ours, json!(years), Value::Null).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{years}"
        );
    }
    for years in [1, 2, 3, 5, 7] {
        let step = json!({ "seconds": 60 });
        post(&app, "", "/api/demo/clock/advance", step).await;
        assert_eq!(
            set(&app, &elena, ours, json!(years), Value::Null).await,
            StatusCode::NO_CONTENT
        );
    }
    // Guardar lo mismo no es un cambio.
    set(&app, &elena, ours, json!(7), Value::Null).await;
    let (_, activity) = get(&app, &elena, "/api/activity?kind=retention").await;
    let entries = activity["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0]["person"], "Elena Duarte");
    assert_eq!(
        (&entries[0]["before"], &entries[0]["after"]),
        (
            &json!({ "calls_years": 5, "texts_years": null }),
            &json!({ "calls_years": 7, "texts_years": null })
        )
    );
    // Es de toda la empresa: supervisión no lo ve.
    let marcos = login(&app, "marcos").await;
    let (_, activity) = get(&app, &marcos, "/api/activity?kind=retention").await;
    assert_eq!(activity["entries"], json!([]));
}

#[sqlx::test]
async fn cada_dia_se_anota_cuanto_se_borro_sin_decir_de_quien(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    // Más de una tanda: en Actividad es una sola línea.
    call(&app, &pool, "answered", "8 years").await;
    for number in 0..250 {
        text(&pool, organization, &format!("Texto {number}"), "8 years").await;
    }
    next_night(&pool).await;
    assert_eq!(count(&pool, "messages").await, 0);
    assert!(count(&pool, "purges").await > 1);
    let (_, activity) = get(&app, &elena, "/api/activity?kind=purge").await;
    let entries = activity["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (&entries[0]["calls"], &entries[0]["texts"]),
        (&json!(1), &json!(250))
    );
    for key in ["person", "contact", "location"] {
        assert_eq!(entries[0][key], Value::Null, "{key}");
    }
    // Un día sin nada que borrar no se anota.
    next_night(&pool).await;
    let (_, activity) = get(&app, &elena, "/api/activity?kind=purge").await;
    assert_eq!(activity["entries"].as_array().unwrap().len(), 1);
    // Lo anotado no se cambia.
    assert!(
        sqlx::query("UPDATE purges SET calls = 0")
            .execute(&pool)
            .await
            .is_err()
    );
}

#[sqlx::test]
async fn los_informes_de_las_semanas_borradas_no_cambian(pool: PgPool) {
    let app = sample_demo(&pool).await;
    let organization = mine(&pool).await;
    let lucia = login(&app, "lucia").await;
    let answered = call(&app, &pool, "answered", "0").await;
    let missed = call(&app, &pool, "voicemail", "0").await;
    let tags = json!({ "tags": ["appointment_requested", "appointment_booked"] });
    let path = format!("/api/calls/{answered}/tags");
    send(&app, &lucia, "PUT", &path, Some(tags)).await;
    sqlx::query(
        "INSERT INTO call_answers (call_id, leg, user_id)
         SELECT k.id, 1, u.id FROM calls k, users u WHERE k.id = $1 AND u.email = 'lucia@demo.example'",
    )
    .bind(answered)
    .execute(&pool)
    .await
    .unwrap();
    close(&pool, missed).await;
    outbound(&pool, "i.1", "lucia@demo.example", "0").await;
    text(&pool, organization, "Hola", "0").await;
    // Todo pasó el miércoles de una semana de hace años; la cita se agendó la semana siguiente.
    const WEDNESDAY: &str = "'2020-03-04 18:00+00'::timestamptz";
    for sql in [
        format!("UPDATE calls SET started_at = {WEDNESDAY}, ended_at = {WEDNESDAY} + interval '5 minutes'"),
        format!("UPDATE outbound_calls SET started_at = {WEDNESDAY}, ended_at = {WEDNESDAY} + interval '5 minutes'"),
        format!("UPDATE messages SET at = {WEDNESDAY}"),
        format!(
            "INSERT INTO appointments (id, organization_id, location_id, contact_id, call_id, starts_at, minutes, booked_at)
             SELECT gen_random_uuid(), organization_id, location_id, contact_id, id, {WEDNESDAY} + interval '8 days', 30,
                    {WEDNESDAY} + interval '7 days' FROM calls WHERE id = '{answered}'"
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&pool).await.unwrap();
    }
    // Vuelve a llamar un mes después de la primera vez: ya no es nueva.
    let again = call(&app, &pool, "answered", "0").await;
    sqlx::query("UPDATE calls SET started_at = now() - interval '20 days', ended_at = now() - interval '20 days' WHERE id = $1")
        .bind(again)
        .execute(&pool)
        .await
        .unwrap();
    let recent: String = sqlx::query_scalar(
        "SELECT date_trunc('week', (now() - interval '20 days') AT TIME ZONE 'America/Chicago')::date::text",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let elena = login(&app, "elena").await;
    let weeks = ["2020-03-02".to_owned(), "2020-03-09".to_owned(), recent];
    let mut before = Vec::new();
    for week in &weeks {
        let (status, report) = get(&app, &elena, &format!("/api/reports/weekly?week={week}")).await;
        assert_eq!(status, StatusCode::OK, "{report}");
        before.push(report);
    }
    assert_eq!(
        ["calls", "lost", "first_time", "outbound", "texts", "booked"]
            .map(|key| before[0][key].as_i64().unwrap()),
        [2, 1, 2, 1, 1, 1]
    );
    assert_eq!(before[1]["appointments"]["from_calls"], 1);

    // Primero los mensajes y otro día las llamadas: la semana se guarda una vez, entera.
    set(&app, &elena, organization, Value::Null, json!(1)).await;
    next_night(&pool).await;
    set(&app, &elena, organization, json!(1), json!(1)).await;
    next_night(&pool).await;
    assert_eq!(count(&pool, "calls").await, 1);
    assert_eq!(count(&pool, "messages").await, 0);
    for (week, before) in weeks.iter().zip(before) {
        let (_, after) = get(&app, &elena, &format!("/api/reports/weekly?week={week}")).await;
        assert_eq!(after, before, "{week}");
    }
    // De quien llamó queda solo el día de la primera vez.
    let first: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT first_called_on::text FROM contacts WHERE first_called_on IS NOT NULL",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(first, ["2020-03-04"]);
    // Las cifras guardadas no dicen nada de pacientes.
    let kept: String =
        sqlx::query_scalar("SELECT string_agg(figures::text, '') FROM weekly_figures")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!kept.contains("Ejemplo") && !kept.contains("+1"), "{kept}");
}

#[sqlx::test]
async fn el_audio_que_quedara_tambien_se_borra(pool: PgPool) {
    let app = demo(&pool).await;
    let organization = mine(&pool).await;
    let old = call(&app, &pool, "answered", "8 years").await;
    voice(&pool, old, "a.1", "0").await;
    sqlx::query("UPDATE voice_calls SET has_recording = true")
        .execute(&pool)
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("rc-connect-plazo-{}", std::process::id()));
    for folder in ["grabaciones", "mensajes"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    let file = dir.join("grabaciones/a.1.cifrado");
    std::fs::write(&file, "audio").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(
            std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 365 * 86_400),
        )
        .unwrap();
    let elena = login(&app, "elena").await;
    set(&app, &elena, organization, json!(1), Value::Null).await;
    next_night(&pool).await;
    let store = Store {
        dir: dir.clone(),
        key: AudioKey::parse(&"0a".repeat(32)).unwrap(),
        days: 90,
    };
    store.tidy(&pool).await.unwrap();
    assert!(!file.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
