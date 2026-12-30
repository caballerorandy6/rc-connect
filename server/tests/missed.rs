//! El mensaje que sale solo tras una llamada perdida: cuándo sale, cuándo no, y que nunca salga dos veces.

mod common;

use axum::http::StatusCode;
use chrono::{TimeDelta, Utc};
use common::{demo, get, login, post, send};
use rc_connect::{
    MIGRATOR,
    call_log::{CallRef, record},
    calls::{Event, EventKind, Target, Unreached},
    carriers::SmsCarrier,
    missed::send_due,
    retention,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const ANA: &str = "+17135550100";
const STRANGER: &str = "+17135559876";
const JACARANDA: &str = "SELECT id FROM locations WHERE name = 'Clínica Jacaranda'";

/// Las clínicas de la demo con la hora de verdad, como en una red real.
async fn clinics(pool: &PgPool) -> axum::Router {
    let app = demo(pool).await;
    run(pool, "DELETE FROM demo_clock").await;
    app
}

async fn run(pool: &PgPool, sql: &'static str) {
    sqlx::query(sql).execute(pool).await.unwrap();
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn texts(pool: &PgPool) -> i64 {
    count(pool, "SELECT count(*) FROM messages WHERE automatic").await
}

fn ringing() -> EventKind {
    EventKind::Ringing {
        leg: 1,
        target: Target::Agent,
    }
}

fn unreached(reason: Unreached) -> EventKind {
    EventKind::NotReached { leg: 1, reason }
}

fn lost() -> Vec<EventKind> {
    vec![
        EventKind::Started,
        ringing(),
        unreached(Unreached::NoAnswer),
        EventKind::Ended,
    ]
}

/// Una llamada a Clínica Jacaranda que acabó hace esos minutos. Repetir el número repite la llamada.
async fn call_as(
    pool: &PgPool,
    number: u128,
    caller: Option<&str>,
    kinds: Vec<EventKind>,
    minutes_ago: i64,
) -> Uuid {
    let id = Uuid::from_u128(0xF00D_0000 + number);
    let (location_id, organization_id): (Uuid, Uuid) = sqlx::query_as(
        "SELECT id, organization_id FROM locations WHERE name = 'Clínica Jacaranda'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let people: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM contacts WHERE location_id = $1 AND phone = $2")
            .bind(location_id)
            .bind(caller)
            .fetch_all(pool)
            .await
            .unwrap();
    let call = CallRef {
        id,
        organization_id,
        location_id,
        contact_id: match people[..] {
            [person] => Some(person),
            _ => None,
        },
    };
    let end = Utc::now() - TimeDelta::minutes(minutes_ago);
    let steps = kinds.len() as i32;
    let mut tx = pool.begin().await.unwrap();
    for (sequence, kind) in (0..).zip(kinds) {
        let event = Event {
            key: format!("paso-{sequence}"),
            sequence,
            at: end - TimeDelta::seconds(i64::from(steps - 1 - sequence)),
            kind,
        };
        record(&mut tx, &call, &event).await.unwrap();
        sqlx::query(
            "INSERT INTO voice_calls (call_id, voice_id, dialed, shift, caller)
             VALUES ($1, $2, '8001', interval '0', $3) ON CONFLICT (call_id) DO NOTHING",
        )
        .bind(id)
        .bind(number.to_string())
        .bind(caller)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

async fn miss(pool: &PgPool, number: u128, caller: &str) -> Uuid {
    call_as(pool, number, Some(caller), lost(), 0).await
}

async fn sweep(pool: &PgPool) -> usize {
    send_due(pool, &SmsCarrier::Demo).await.unwrap()
}

/// Por qué no salió el de esa llamada. Vacío: salió.
async fn skipped(pool: &PgPool, call: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT skipped FROM missed_call_texts WHERE call_id = $1")
        .bind(call)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn ana(pool: &PgPool) -> String {
    let id: Uuid = sqlx::query_scalar("SELECT id FROM contacts WHERE phone = $1")
        .bind(ANA)
        .fetch_one(pool)
        .await
        .unwrap();
    format!("/api/contacts/{id}")
}

#[sqlx::test]
async fn sale_con_cada_forma_de_no_ser_atendida_y_no_con_las_demas(pool: PgPool) {
    let _ = clinics(&pool).await;
    let answered = EventKind::Answered { leg: 1 };
    let machine = EventKind::Ringing {
        leg: 1,
        target: Target::PhoneSystem,
    };
    let cases = [
        ("missed", lost(), 1),
        (
            "busy",
            vec![
                EventKind::Started,
                unreached(Unreached::Busy),
                EventKind::Ended,
            ],
            1,
        ),
        (
            "failed",
            vec![
                EventKind::Started,
                unreached(Unreached::Failed),
                EventKind::Ended,
            ],
            1,
        ),
        (
            "voicemail",
            vec![
                EventKind::Started,
                EventKind::VoicemailLeft,
                EventKind::Ended,
            ],
            1,
        ),
        // Con la clínica cerrada.
        (
            "missed",
            vec![EventKind::Started, EventKind::Closed, EventKind::Ended],
            1,
        ),
        (
            "answered",
            vec![
                EventKind::Started,
                ringing(),
                answered.clone(),
                EventKind::Ended,
            ],
            0,
        ),
        (
            "unconfirmed",
            vec![EventKind::Started, machine, answered, EventKind::Ended],
            0,
        ),
        ("in_progress", vec![EventKind::Started, ringing()], 0),
    ];
    for (number, (outcome, kinds, expected)) in (0_u128..).zip(cases) {
        let phone = format!("+1832555{:04}", 1000 + number);
        let id = call_as(&pool, number, Some(&phone), kinds, 0).await;
        let saved: String = sqlx::query_scalar("SELECT outcome FROM calls WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(saved, outcome);
        assert_eq!(sweep(&pool).await, expected, "{outcome}");
    }
}

#[sqlx::test]
async fn se_ve_como_automatico_y_no_toca_la_tarea_ni_cuenta_como_recibido(pool: PgPool) {
    let app = clinics(&pool).await;
    let lucia = login(&app, "lucia").await;
    let id = miss(&pool, 1, ANA).await;
    let task = "SELECT to_jsonb(t)::text FROM tasks t";
    let before: String = sqlx::query_scalar(task).fetch_one(&pool).await.unwrap();
    assert_eq!(sweep(&pool).await, 1);
    assert_eq!(skipped(&pool, id).await, None);

    let (_, inbox) = get(&app, &lucia, "/api/tasks").await;
    assert_eq!(inbox["unread"], 0);
    assert_eq!(inbox["tasks"][0]["status"], "open");
    assert_eq!(inbox["tasks"][0]["seconds_to_first_attempt"], Value::Null);
    let after: String = sqlx::query_scalar(task).fetch_one(&pool).await.unwrap();
    assert_eq!(before, after);

    let (_, list) = get(&app, &lucia, "/api/conversations").await;
    assert_eq!(
        (
            &list[0]["last_incoming"],
            &list[0]["last_automatic"],
            &list[0]["unread"]
        ),
        (&json!(false), &json!(true), &json!(0))
    );
    let path = format!("{}/messages/open", ana(&pool).await);
    let (_, thread) = post(&app, &lucia, &path, json!({})).await;
    let message = &thread["messages"][0];
    assert_eq!(
        (
            &message["automatic"],
            &message["person"],
            &message["status"]
        ),
        (&json!(true), &Value::Null, &json!("delivered"))
    );
    assert_eq!(
        message["body"],
        "Hola, Ana. Recibimos su llamada a Clínica Jacaranda. ¿A qué hora le viene bien que le llamemos? Responda ALTO o STOP para no recibir más mensajes."
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM messages WHERE is_read").await,
        0
    );

    // En el historial y en Actividad consta que salió solo, no que escribiera el paciente.
    let marcos = login(&app, "marcos").await;
    let (_, activity) = get(&app, &marcos, "/api/activity?kind=message").await;
    let (_, events) = get(&app, &lucia, &format!("{}/events", ana(&pool).await)).await;
    let past = events
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["kind"] == "message");
    for entry in [&activity["entries"][0], past.unwrap()] {
        assert_eq!(
            (&entry["automatic"], &entry["person"]),
            (&json!(true), &Value::Null)
        );
    }

    // Lo que contesta el paciente sí es suyo y sí queda sin leer.
    let (status, _) = post(
        &app,
        "",
        "/api/demo/texts",
        json!({ "body": "A las cinco" }),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, inbox) = get(&app, &lucia, "/api/tasks").await;
    assert_eq!(inbox["unread"], 1);
}

#[sqlx::test]
async fn en_ingles_si_la_empresa_trabaja_en_ingles(pool: PgPool) {
    let _ = clinics(&pool).await;
    run(&pool, "UPDATE organizations SET default_locale = 'en'").await;
    miss(&pool, 1, ANA).await;
    assert_eq!(sweep(&pool).await, 1);
    let body: String = sqlx::query_scalar("SELECT body FROM messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        body.starts_with("Hi Ana, we received your call to Clínica Jacaranda."),
        "{body}"
    );
}

#[sqlx::test]
async fn a_un_desconocido_le_llega_sin_nombre_y_su_siguiente_llamada_se_suma_a_la_misma_tarea(
    pool: PgPool,
) {
    let app = clinics(&pool).await;
    miss(&pool, 1, STRANGER).await;
    assert_eq!(sweep(&pool).await, 1);
    let (name, body): (String, String) = sqlx::query_as(
        "SELECT c.name, m.body FROM messages m JOIN contacts c ON c.id = m.contact_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, STRANGER);
    assert!(body.starts_with("Hola. Recibimos su llamada"), "{body}");
    assert!(!body.contains("555"));

    miss(&pool, 2, STRANGER).await;
    assert_eq!(sweep(&pool).await, 0);
    let lucia = login(&app, "lucia").await;
    let (_, inbox) = get(&app, &lucia, "/api/tasks").await;
    let tasks = inbox["tasks"].as_array().unwrap();
    assert_eq!((tasks.len(), &tasks[0]["calls"]), (1, &json!(2)));
}

#[sqlx::test]
async fn con_dos_personas_en_un_telefono_no_se_supone_el_nombre(pool: PgPool) {
    let _ = clinics(&pool).await;
    run(
        &pool,
        "INSERT INTO contacts (id, organization_id, location_id, name, phone)
         SELECT gen_random_uuid(), organization_id, location_id, 'Pablo Ejemplo', phone
         FROM contacts WHERE phone = '+17135550100'",
    )
    .await;
    miss(&pool, 1, ANA).await;
    assert_eq!(sweep(&pool).await, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM messages WHERE body LIKE 'Hola. %'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM contacts WHERE phone = '+17135550100'"
        )
        .await,
        2
    );
}

#[sqlx::test]
async fn no_sale_si_la_clinica_no_puede_o_no_quiere_o_la_persona_no_quiere(pool: PgPool) {
    let _ = clinics(&pool).await;
    let cases = [
        (
            "off",
            "UPDATE locations SET missed_call_text = false",
            "UPDATE locations SET missed_call_text = true",
        ),
        (
            "no_sender",
            "UPDATE locations SET sms_registration = 'pending'",
            "UPDATE locations SET sms_registration = 'approved'",
        ),
        (
            "no_sender",
            "UPDATE locations SET sms_number = NULL WHERE name = 'Clínica Jacaranda'",
            "UPDATE locations SET sms_number = '+12815550101' WHERE name = 'Clínica Jacaranda'",
        ),
        (
            "opted_out",
            "UPDATE contacts SET no_texts = true",
            "UPDATE contacts SET no_texts = false",
        ),
        (
            "no_sender",
            "DELETE FROM location_modules WHERE module = 'texting'",
            "INSERT INTO location_modules (location_id, module) SELECT id, 'texting' FROM locations",
        ),
    ];
    for (number, (why, set, undo)) in (1_u128..).zip(cases) {
        run(&pool, set).await;
        let id = miss(&pool, number, ANA).await;
        assert_eq!(sweep(&pool).await, 0, "{set}");
        assert_eq!(skipped(&pool, id).await.as_deref(), Some(why), "{set}");
        run(&pool, undo).await;
        // Lo ya decidido no se vuelve a mirar: encenderlo después no escribe a quien llamó antes.
        assert_eq!(sweep(&pool).await, 0, "{undo}");
    }
    assert_eq!(texts(&pool).await, 0);
    // Con todo en su sitio, sale.
    miss(&pool, 99, ANA).await;
    assert_eq!(sweep(&pool).await, 1);
}

#[sqlx::test]
async fn no_sale_a_un_numero_oculto_o_que_no_es_valido(pool: PgPool) {
    let _ = clinics(&pool).await;
    for (number, caller) in (1..).zip([None, Some("8001"), Some("+15"), Some("+529991234567")]) {
        let id = call_as(&pool, number, caller, lost(), 0).await;
        assert_eq!(sweep(&pool).await, 0, "{caller:?}");
        assert_eq!(skipped(&pool, id).await.as_deref(), Some("no_phone"));
    }
}

#[sqlx::test]
async fn como_mucho_uno_cada_veinticuatro_horas(pool: PgPool) {
    let _ = clinics(&pool).await;
    miss(&pool, 1, ANA).await;
    assert_eq!(sweep(&pool).await, 1);
    let second = miss(&pool, 2, ANA).await;
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(skipped(&pool, second).await.as_deref(), Some("recent"));
    // Otra persona no tiene nada que ver.
    miss(&pool, 3, STRANGER).await;
    assert_eq!(sweep(&pool).await, 1);
    run(&pool, "UPDATE messages SET at = at - interval '25 hours'").await;
    miss(&pool, 4, ANA).await;
    assert_eq!(sweep(&pool).await, 1);
}

#[sqlx::test]
async fn no_sale_si_alguien_ya_la_atendio_despues_de_esa_llamada(pool: PgPool) {
    let app = clinics(&pool).await;
    let lucia = login(&app, "lucia").await;
    let write = format!("{}/messages", ana(&pool).await);
    let act = async |call: Uuid, action: Value| {
        let path = format!("/api/tasks/{call}/actions");
        let (status, body) = post(&app, &lucia, &path, action).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    };
    let refused = async |call: Uuid, what: &str| {
        assert_eq!(sweep(&pool).await, 0, "{what}");
        assert_eq!(
            skipped(&pool, call).await.as_deref(),
            Some("attended"),
            "{what}"
        );
        run(&pool, "DELETE FROM calls").await;
        run(&pool, "DELETE FROM messages").await;
        run(&pool, "DELETE FROM outbound_calls").await;
    };

    let call = miss(&pool, 1, ANA).await;
    let (status, _) = post(&app, &lucia, &write, json!({ "body": "Le llamo ahora" })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    refused(call, "le escribió").await;

    let call = miss(&pool, 2, ANA).await;
    act(call, json!({ "action": "claim" })).await;
    act(call, json!({ "action": "dismiss", "reason": "Resuelto" })).await;
    refused(call, "cerró la tarea").await;

    let call = miss(&pool, 3, ANA).await;
    act(call, json!({ "action": "claim" })).await;
    act(call, json!({ "action": "attempt", "result": "contacted" })).await;
    refused(call, "habló desde otro teléfono").await;

    let call = miss(&pool, 4, ANA).await;
    run(
        &pool,
        "INSERT INTO outbound_calls (voice_id, organization_id, location_id, phone, shift, started_at, answered_at)
         SELECT '9.9', organization_id, id, '+17135550100', '0', now(), now()
         FROM locations WHERE name = 'Clínica Jacaranda'",
    )
    .await;
    refused(call, "la están llamando y contestó").await;

    let call = call_as(&pool, 5, Some(ANA), lost(), 2).await;
    let talk = |end: bool| {
        let mut kinds = vec![
            EventKind::Started,
            ringing(),
            EventKind::Answered { leg: 1 },
        ];
        kinds.extend(end.then_some(EventKind::Ended));
        kinds
    };
    call_as(&pool, 6, Some(ANA), talk(true), 0).await;
    refused(call, "volvió a llamar y la atendieron").await;

    let call = call_as(&pool, 7, Some(ANA), lost(), 2).await;
    call_as(&pool, 8, Some(ANA), talk(false), 0).await;
    refused(call, "está hablando ahora mismo").await;

    // Corregir el resultado a «contestada» también es haberla atendido.
    let call = miss(&pool, 9, ANA).await;
    let path = format!("/api/calls/{call}/corrections");
    let fixed = json!({ "outcome": "answered", "reason": "Hablé con ella" });
    assert_eq!(
        post(&app, &lucia, &path, fixed).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(sweep(&pool).await, 0);

    // Y al revés: corregir una que sí contestaron no escribe a nadie.
    run(&pool, "DELETE FROM calls").await;
    let call = call_as(&pool, 10, Some(ANA), talk(true), 0).await;
    let path = format!("/api/calls/{call}/corrections");
    let fixed = json!({ "outcome": "missed", "reason": "Se cortó" });
    assert_eq!(
        post(&app, &lucia, &path, fixed).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(texts(&pool).await, 0);
}

#[sqlx::test]
async fn lo_de_antes_de_la_llamada_o_un_intento_sin_respuesta_no_es_haberla_atendido(pool: PgPool) {
    let app = clinics(&pool).await;
    let lucia = login(&app, "lucia").await;
    let write = format!("{}/messages", ana(&pool).await);
    post(&app, &lucia, &write, json!({ "body": "Hola" })).await;
    run(&pool, "UPDATE messages SET at = at - interval '1 hour'").await;
    let call = miss(&pool, 1, ANA).await;
    for action in [
        json!({ "action": "claim" }),
        json!({ "action": "attempt", "result": "no_answer" }),
    ] {
        let path = format!("/api/tasks/{call}/actions");
        assert_eq!(post(&app, &lucia, &path, action).await.0, StatusCode::OK);
    }
    assert_eq!(sweep(&pool).await, 1);
}

#[sqlx::test]
async fn no_hay_nada_retroactivo(pool: PgPool) {
    let _ = clinics(&pool).await;
    let late = call_as(&pool, 1, Some(ANA), lost(), 16).await;
    let ancient = call_as(&pool, 2, Some(ANA), lost(), 60 * 24 * 30).await;
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(skipped(&pool, late).await.as_deref(), Some("late"));
    let decided: Option<Uuid> =
        sqlx::query_scalar("SELECT call_id FROM missed_call_texts WHERE call_id = $1")
            .bind(ancient)
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(decided, None);
    // Reciente, pero de antes de que la clínica tuviera el mensaje: sus eventos se leen al actualizar.
    run(
        &pool,
        "UPDATE locations SET missed_call_text_since = now() - interval '5 minutes'",
    )
    .await;
    let before = call_as(&pool, 3, Some(ANA), lost(), 6).await;
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(skipped(&pool, before).await.as_deref(), Some("late"));
    call_as(&pool, 4, Some(ANA), lost(), 4).await;
    assert_eq!(sweep(&pool).await, 1);
}

#[sqlx::test]
async fn con_el_reloj_de_la_demo_parado_cuenta_la_hora_de_verdad(pool: PgPool) {
    let _ = demo(&pool).await;
    // Una llamada de la centralita: el reloj de la demo se quedó en su final hace media hora.
    let call = call_as(&pool, 1, Some(ANA), lost(), 30).await;
    run(
        &pool,
        "UPDATE voice_calls SET shift = (SELECT now FROM demo_clock) - (now() - interval '30 minutes')",
    )
    .await;
    run(
        &pool,
        "UPDATE calls SET ended_at = (SELECT now FROM demo_clock)",
    )
    .await;
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(skipped(&pool, call).await.as_deref(), Some("late"));
}

#[sqlx::test]
async fn dos_procesos_eventos_repetidos_y_un_reinicio_mandan_uno_solo(pool: PgPool) {
    let _ = clinics(&pool).await;
    miss(&pool, 1, ANA).await;
    // Dos llamadas seguidas de la misma persona, atendidas a la vez por varios procesos.
    miss(&pool, 2, ANA).await;
    let (a, b, c, d) = tokio::join!(sweep(&pool), sweep(&pool), sweep(&pool), sweep(&pool));
    // Si alguno encontró ocupada a la persona, lo remata el repaso siguiente.
    let again = sweep(&pool).await;
    assert_eq!(a + b + c + d + again, 1);
    // Los mismos eventos otra vez, como al releer el archivo de la centralita.
    miss(&pool, 1, ANA).await;
    miss(&pool, 2, ANA).await;
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(texts(&pool).await, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM missed_call_texts").await,
        2
    );
}

#[sqlx::test]
async fn si_la_llamada_esta_ocupada_cede_el_mensaje_y_sale_despues(pool: PgPool) {
    let _ = clinics(&pool).await;
    let call = miss(&pool, 1, ANA).await;
    let mut busy = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM calls WHERE id = $1 FOR UPDATE")
        .bind(call)
        .execute(&mut *busy)
        .await
        .unwrap();
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM missed_call_texts").await,
        0
    );
    busy.rollback().await.unwrap();
    assert_eq!(sweep(&pool).await, 1);
}

#[sqlx::test]
async fn una_clinica_de_verdad_sin_proveedor_no_lo_da_por_enviado_ni_pierde_la_tarea(pool: PgPool) {
    let _ = clinics(&pool).await;
    run(&pool, "UPDATE organizations SET is_demo = false").await;
    miss(&pool, 1, ANA).await;
    sweep(&pool).await;
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM messages WHERE automatic AND status = 'failed'"
        )
        .await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM tasks WHERE status = 'open'").await,
        1
    );
    // No se reintenta.
    assert_eq!(sweep(&pool).await, 0);
    assert_eq!(texts(&pool).await, 1);
}

#[sqlx::test]
async fn viene_encendido_y_lo_cambia_quien_lleva_los_ajustes(pool: PgPool) {
    let app = demo(&pool).await;
    let elena = login(&app, "elena").await;
    let organization: Uuid = sqlx::query_scalar(
        "SELECT organization_id FROM locations WHERE name = 'Clínica Jacaranda'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let new = json!({ "organization_id": organization, "name": "Clínica Olmo" });
    assert_eq!(
        post(&app, &elena, "/api/clinics", new).await.0,
        StatusCode::OK
    );
    let (_, clinics) = get(&app, &elena, "/api/clinics").await;
    assert_eq!(clinics.as_array().unwrap().len(), 18);
    for clinic in clinics.as_array().unwrap() {
        assert_eq!(clinic["missed_call_text"], true, "{}", clinic["location"]);
    }

    let id: Uuid = sqlx::query_scalar(JACARANDA)
        .fetch_one(&pool)
        .await
        .unwrap();
    let path = format!("/api/clinics/{id}");
    let marcos = login(&app, "marcos").await;
    let current = async || {
        let (_, clinics) = get(&app, &marcos, "/api/clinics").await;
        let list = clinics.as_array().unwrap().clone();
        list.into_iter()
            .find(|clinic| clinic["id"] == json!(id))
            .unwrap()
    };
    let put =
        async |cookie: &str, body: Value| send(&app, cookie, "PUT", &path, Some(body)).await.0;
    let mut body = current().await;
    body["missed_call_text"] = json!(false);
    let lucia = login(&app, "lucia").await;
    assert_eq!(put(&lucia, body.clone()).await, StatusCode::FORBIDDEN);
    assert_eq!(put(&marcos, body.clone()).await, StatusCode::NO_CONTENT);
    assert_eq!(current().await["missed_call_text"], false);

    // Una página antigua no manda este ajuste: guardar otra cosa no lo enciende.
    let mut old = body.clone();
    old.as_object_mut().unwrap().remove("missed_call_text");
    old["menu"] = json!(!old["menu"].as_bool().unwrap());
    assert_eq!(put(&marcos, old).await, StatusCode::NO_CONTENT);
    let now = current().await;
    assert_eq!(now["missed_call_text"], false);

    let mut on = now;
    on["missed_call_text"] = json!(true);
    assert_eq!(put(&marcos, on).await, StatusCode::NO_CONTENT);
    let (_, activity) = get(&app, &marcos, "/api/activity?kind=settings").await;
    let changed: Vec<_> = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["person"].clone(), entry["changed"][0].clone()))
        .collect();
    let who = json!("Marcos Vidal");
    assert_eq!(
        changed.first(),
        Some(&(who.clone(), json!("missed_call_text_on")))
    );
    assert_eq!(changed.last(), Some(&(who, json!("missed_call_text_off"))));
    // Desde que se vuelve a encender, no antes.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM locations WHERE missed_call_text_since > now() - interval '1 minute'
                      AND name = 'Clínica Jacaranda'").await,
        1
    );
}

#[sqlx::test]
async fn no_cuenta_en_el_informe_y_se_borra_con_su_plazo(pool: PgPool) {
    let app = clinics(&pool).await;
    miss(&pool, 1, ANA).await;
    assert_eq!(sweep(&pool).await, 1);
    let lucia = login(&app, "lucia").await;
    let write = format!("{}/messages", ana(&pool).await);
    post(&app, &lucia, &write, json!({ "body": "Hola" })).await;
    let (organization, location): (Uuid, Uuid) = sqlx::query_as(
        "SELECT organization_id, id FROM locations WHERE name = 'Clínica Jacaranda'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    run(&pool, "UPDATE messages SET at = at - interval '8 years'").await;
    run(&pool, "UPDATE organizations SET keep_texts_years = 7").await;
    let mut tx = pool.begin().await.unwrap();
    let deleted = retention::batch(&mut tx, organization).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(deleted.texts, 2);
    assert_eq!(texts(&pool).await, 0);
    // Las cifras que quedan guardadas cuentan solo el que escribió una persona.
    let kept: i64 = sqlx::query_scalar(
        "SELECT sum((figures ->> 'texts')::bigint)::bigint FROM weekly_figures WHERE location_id = $1",
    )
    .bind(location)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept, 1);
}

#[sqlx::test(migrations = false)]
async fn al_actualizar_queda_encendido_en_las_que_ya_existen_y_no_escribe_por_lo_anterior(
    pool: PgPool,
) {
    MIGRATOR.run_to(42, &pool).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organizations (id, name, timezone, default_locale)
         VALUES (gen_random_uuid(), 'Empresa', 'America/Chicago', 'es');
         INSERT INTO locations (id, organization_id, name, sms_number, sms_registration)
         SELECT gen_random_uuid(), id, 'Clínica Jacaranda', '+12815550101', 'approved' FROM organizations;
         INSERT INTO location_modules (location_id, module) SELECT id, 'texting' FROM locations;
         INSERT INTO contacts (id, organization_id, location_id, name, phone)
         SELECT gen_random_uuid(), organization_id, id, 'Ana Ejemplo', '+17135550100' FROM locations;
         INSERT INTO messages (organization_id, location_id, contact_id, body, at, status)
         SELECT organization_id, location_id, id, 'Hola', now(), 'received' FROM contacts",
    )
    .execute(&pool)
    .await
    .unwrap();
    let before = miss(&pool, 1, ANA).await;
    MIGRATOR.run(&pool).await.unwrap();
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM locations WHERE missed_call_text"
        )
        .await,
        1
    );
    // Terminó antes, pero sus eventos se leen ya con la versión nueva.
    let read_late = call_as(&pool, 2, Some(STRANGER), lost(), 1).await;
    assert_eq!(sweep(&pool).await, 0);
    for call in [before, read_late] {
        assert_eq!(skipped(&pool, call).await.as_deref(), Some("late"));
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM messages WHERE status = 'received' AND NOT automatic"
        )
        .await,
        1
    );
    miss(&pool, 3, ANA).await;
    sweep(&pool).await;
    assert_eq!(texts(&pool).await, 1);
}
