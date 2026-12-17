//! Lo que anota la centralita llega a las llamadas y a la bandeja una sola vez.

mod common;

use std::path::{Path, PathBuf};

use axum::{Router, http::StatusCode};
use common::{get, login, post};
use rc_connect::{
    routes, seed,
    voice::{Voice, catch_up},
};
use serde_json::{Value, json};
use sqlx::PgPool;

struct Pbx {
    app: Router,
    dir: PathBuf,
    log: PathBuf,
}

async fn pbx(pool: &PgPool, name: &str) -> Pbx {
    let dir = std::env::temp_dir().join(format!("rc-connect-{}-{name}", std::process::id()));
    for part in ["eventos", "mensajes", "grabaciones"] {
        std::fs::create_dir_all(dir.join(part)).unwrap();
    }
    seed::ensure_seeded(pool).await.unwrap();
    let voice = Voice {
        dir: dir.clone(),
        ws_url: "ws://127.0.0.1:8090/ws".into(),
        turn_url: "turn:127.0.0.1:3480".into(),
        password: "x".into(),
    };
    let log = dir.join("eventos/eventos.csv");
    let app = routes::app(
        pool.clone(),
        true,
        Some(voice),
        None,
        Path::new("no-existe"),
    );
    Pbx { app, dir, log }
}

/// Cada paso con los segundos desde que entra la llamada.
fn lines(call: &str, steps: &[(u32, &str)]) -> String {
    steps
        .iter()
        .map(|(second, step)| {
            let at = 1_797_440_500 + second;
            format!("{at}.000000|{{\"extra\":\"{step}|{call}|8001|+17135550100\"}}\n")
        })
        .collect()
}

async fn calls(app: &Router, cookie: &str) -> Vec<Value> {
    get(app, cookie, "/api/calls")
        .await
        .1
        .as_array()
        .unwrap()
        .clone()
}

#[sqlx::test]
async fn una_llamada_transferida_es_una_sola_y_conserva_el_numero(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "transferida").await;
    let cookie = login(&app, "lucia").await;
    let text = lines(
        "1.1",
        &[
            (0, "started|0"),
            (0, "ringing|1"),
            (5, "ANSWER|1"),
            (30, "ringing|2"),
            (35, "ANSWER|2"),
            (60, "ended|2"),
        ],
    );
    // La aplicación lee mientras la centralita escribe, incluso a mitad de una línea.
    for end in [10, text.len() / 2, text.len() / 2 + 1, text.len()] {
        std::fs::write(&log, &text[..end]).unwrap();
        catch_up(&pool, &log).await.unwrap();
    }
    catch_up(&pool, &log).await.unwrap();
    let calls = calls(&app, &cookie).await;
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(
        (&call["outcome"], &call["legs"]),
        (&json!("answered"), &json!(2))
    );
    assert_eq!(
        (&call["dialed"], &call["contact"]),
        (&json!("8001"), &json!("Ana Ejemplo"))
    );
    // Empieza a la hora de la demo y dura lo que duró de verdad.
    assert_eq!(call["started_at"], "2026-12-16T15:00:00Z");
    assert_eq!(call["ended_at"], "2026-12-16T15:01:00Z");
    assert_eq!(get(&app, &cookie, "/api/tasks").await.1["tasks"], json!([]));
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn un_mensaje_de_voz_crea_una_tarea_y_solo_lo_oye_su_sede(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "mensaje").await;
    let steps = [
        (0, "started|0"),
        (0, "ringing|1"),
        (20, "NOANSWER|1"),
        (40, "voicemail|1"),
        (40, "ended|1"),
    ];
    let text = format!("basura\n{}", lines("2.1", &steps));
    std::fs::write(&log, &text).unwrap();
    std::fs::write(dir.join("mensajes/2.1.wav"), "audio").unwrap();
    // Dos copias de la aplicación leyendo a la vez.
    let (one, two) = tokio::join!(catch_up(&pool, &log), catch_up(&pool, &log));
    one.unwrap();
    two.unwrap();

    let cookie = login(&app, "lucia").await;
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
    let task = &list["tasks"][0];
    assert_eq!(
        (&task["outcome"], &task["voicemails"][0]["call_id"]),
        (&json!("voicemail"), &task["call_id"])
    );
    let path = format!("/api/calls/{}/voicemail", task["call_id"].as_str().unwrap());
    for (name, expected) in [
        ("lucia", StatusCode::OK),
        ("tomas", StatusCode::NOT_FOUND),
        ("nadia", StatusCode::NOT_FOUND),
        ("jordan", StatusCode::NOT_FOUND),
        ("alex", StatusCode::NOT_FOUND),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(get(&app, &cookie, &path).await.0, expected, "{name}");
    }

    // Reiniciar la demo no vuelve a traer llamadas viejas, y un archivo nuevo se lee desde el principio.
    post(&app, "", "/api/demo/reset", Value::Null).await;
    catch_up(&pool, &log).await.unwrap();
    assert_eq!(calls(&app, &cookie).await.len(), 0);
    std::fs::write(&log, lines("3.1", &[(0, "started|0")])).unwrap();
    catch_up(&pool, &log).await.unwrap();
    assert_eq!(calls(&app, &cookie).await.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn solo_tiene_telefono_quien_tiene_extension(pool: PgPool) {
    let Pbx { app, dir, .. } = pbx(&pool, "telefono").await;
    for (name, extension) in [
        ("lucia", Some("101")),
        ("marcos", Some("102")),
        ("tomas", Some("104")),
        ("nadia", None),
        ("jordan", None),
    ] {
        let cookie = login(&app, name).await;
        let (_, body) = get(&app, &cookie, "/api/phone").await;
        assert_eq!(
            body["phone"]["account"]["extension"].as_str(),
            extension,
            "{name}"
        );
    }
    assert_eq!(
        get(&app, "", "/api/phone").await.0,
        StatusCode::UNAUTHORIZED
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn cada_companero_dice_si_es_de_mi_clinica_y_donde_trabaja(pool: PgPool) {
    let Pbx { app, dir, .. } = pbx(&pool, "companeros").await;
    let everyone = json!([
        {"name": "Elena Duarte", "extension": "103", "near": false, "locations": []},
        {"name": "Lucía Ferrer", "extension": "101", "near": true, "locations": ["Clínica Jacaranda"]},
        {"name": "Marcos Vidal", "extension": "102", "near": true, "locations": ["Clínica Jacaranda", "Clínica Magnolia"]},
        {"name": "Tomás Rey", "extension": "104", "near": false, "locations": ["Clínica Cedro", "Clínica Laurel"]},
    ]);
    // Elena trabaja para toda la red: no tiene una clínica propia.
    for (name, me, near) in [
        ("lucia", "101", vec!["102"]),
        ("marcos", "102", vec!["101"]),
        ("tomas", "104", vec![]),
        ("elena", "103", vec![]),
    ] {
        let cookie = login(&app, name).await;
        let (_, body) = get(&app, &cookie, "/api/phone").await;
        let expected: Vec<Value> = everyone
            .as_array()
            .unwrap()
            .iter()
            .filter(|person| person["extension"] != me)
            .map(|person| {
                let mut person = person.clone();
                person["near"] = json!(near.contains(&person["extension"].as_str().unwrap()));
                person
            })
            .collect();
        assert_eq!(body["phone"]["colleagues"], json!(expected), "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Un paso con el número de quien llama escrito tal cual.
fn step(call: &str, second: u32, step: &str, caller: &str) -> String {
    let at = 1_797_440_500 + second;
    format!("{at}.000000|{{\"extra\":\"{step}|{call}|8001|{caller}\"}}\n")
}

#[sqlx::test]
async fn de_un_desconocido_se_guarda_el_telefono_y_cuenta_en_los_totales(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "desconocido").await;
    let text: String = [
        ("started|0", 0),
        ("ringing|1", 0),
        ("NOANSWER|1", 20),
        ("ended|1", 21),
    ]
    .iter()
    .flat_map(|(name, second)| {
        [
            step("4.1", *second, name, "+17135559999"),
            step("4.2", *second, name, "anonymous"),
        ]
    })
    .collect();
    std::fs::write(&log, text).unwrap();
    catch_up(&pool, &log).await.unwrap();

    let cookie = login(&app, "lucia").await;
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    let mut phones: Vec<_> = list["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| (task["contact"].as_str(), task["phone"].as_str()))
        .collect();
    phones.sort_unstable();
    assert_eq!(phones, [(None, None), (None, Some("+17135559999"))]);

    let cookie = login(&app, "nadia").await;
    let total = |rows: &Value, name: &str| -> i64 {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| row[name].as_i64().unwrap())
            .sum()
    };
    let (_, campaigns) = get(&app, &cookie, "/api/campaigns").await;
    assert_eq!(
        (total(&campaigns, "calls"), total(&campaigns, "lost_calls")),
        (2, 2)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn si_la_centralita_se_reinicia_la_llamada_a_medias_deja_tarea(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "reinicio").await;
    let mut text = lines("5.1", &[(0, "started|0"), (0, "ringing|1")]);
    std::fs::write(&log, &text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    let cookie = login(&app, "lucia").await;
    assert_eq!(calls(&app, &cookie).await[0]["outcome"], "in_progress");

    // La última línea pudo quedar a medias al caerse.
    text.push_str("1797440510.0\n1797440512.000000|{\"extra\":\"restarted\"}\n");
    std::fs::write(&log, &text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    assert_eq!(calls(&app, &cookie).await[0]["outcome"], "missed");
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn una_linea_que_no_se_puede_guardar_no_bloquea_las_demas(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "bloqueo").await;
    std::fs::write(&log, lines("6.1", &[(0, "started|0"), (0, "ringing|1")])).unwrap();
    catch_up(&pool, &log).await.unwrap();
    // El número cambia de sede a mitad de la llamada.
    sqlx::query(
        "UPDATE phone_lines SET location_id = (SELECT max(id::text)::uuid FROM locations
         WHERE organization_id = phone_lines.organization_id)",
    )
    .execute(&pool)
    .await
    .unwrap();
    // PostgreSQL no admite el carácter nulo: esa línea falla siempre.
    let text = lines("6.1", &[(0, "started|0"), (0, "ringing|1")])
        + &step("6.2", 1, "started|0", "").replace("8001", "8001\\u0000")
        + &lines("6.1", &[(20, "NOANSWER|1"), (21, "ended|1")]);
    std::fs::write(&log, text).unwrap();
    catch_up(&pool, &log).await.unwrap();

    let cookie = login(&app, "lucia").await;
    let calls = calls(&app, &cookie).await;
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["outcome"], "missed");
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn escuchar_un_mensaje_de_voz_queda_anotado(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "escucha").await;
    let steps = [
        (0, "started|0"),
        (0, "ringing|1"),
        (20, "voicemail|1"),
        (20, "ended|1"),
    ];
    std::fs::write(&log, lines("7.1", &steps)).unwrap();
    std::fs::write(dir.join("mensajes/7.1.wav"), "audio").unwrap();
    catch_up(&pool, &log).await.unwrap();
    let cookie = login(&app, "lucia").await;
    let id = calls(&app, &cookie).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    get(&app, &cookie, &format!("/api/calls/{id}/voicemail")).await;

    let owner = login(&app, "elena").await;
    let (_, access) = get(&app, &owner, "/api/recording-access").await;
    let access = access.as_array().unwrap();
    assert_eq!(access.len(), 1);
    assert_eq!(
        (
            &access[0]["person"],
            &access[0]["contact"],
            &access[0]["voicemail"]
        ),
        (&json!("Lucía Ferrer"), &json!("Ana Ejemplo"), &json!(true))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn cada_numero_es_de_su_clinica_y_las_demas_no_ven_la_llamada(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "clinicas").await;
    let text = lines(
        "8.1",
        &[(0, "started|0"), (0, "ringing|1"), (16, "ended|1")],
    );
    std::fs::write(&log, text.replace("8001", "8002")).unwrap();
    catch_up(&pool, &log).await.unwrap();
    for (name, seen) in [("tomas", 1), ("elena", 1), ("lucia", 0), ("marcos", 0)] {
        let cookie = login(&app, name).await;
        assert_eq!(calls(&app, &cookie).await.len(), seen, "{name}");
        let (_, list) = get(&app, &cookie, "/api/tasks").await;
        assert_eq!(list["tasks"].as_array().unwrap().len(), seen, "{name}");
    }
    let cookie = login(&app, "tomas").await;
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    let task = &list["tasks"][0];
    // Ana es paciente de otra clínica: aquí solo se sabe su teléfono.
    assert_eq!(
        (&task["location"], &task["contact"], &task["phone"]),
        (
            &json!("Clínica Cedro"),
            &Value::Null,
            &json!("+17135550100")
        )
    );
    let (_, caller) = get(&app, "", "/api/demo/caller").await;
    assert_eq!(
        caller["lines"],
        json!([
            { "number": "8001", "location": "Clínica Jacaranda" },
            { "number": "8002", "location": "Clínica Cedro" }
        ])
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn la_grabacion_solo_la_oye_quien_tiene_permiso_y_cada_intento_queda_anotado(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "grabada").await;
    let answered = [
        (0, "started|0"),
        (5, "ringing|1"),
        (9, "ANSWER|1"),
        (30, "recorded|1"),
        (30, "ended|1"),
    ];
    // Nadie contestó: no hay conversación que guardar.
    let missed = [
        (60, "started|0"),
        (65, "ringing|1"),
        (70, "recorded|1"),
        (70, "ended|1"),
    ];
    std::fs::write(&log, lines("7.1", &answered) + &lines("7.2", &missed)).unwrap();
    std::fs::write(dir.join("grabaciones/7.1.wav"), "audio").unwrap();
    catch_up(&pool, &log).await.unwrap();

    let id: uuid::Uuid = sqlx::query_scalar("SELECT call_id FROM voice_calls WHERE has_recording")
        .fetch_one(&pool)
        .await
        .unwrap();
    let path = format!("/api/calls/{id}/recording");
    for (name, expected, listed) in [
        ("elena", StatusCode::OK, 1),
        ("marcos", StatusCode::OK, 1),
        // Recepción atiende la llamada, pero no tiene permiso para escucharla.
        ("lucia", StatusCode::FORBIDDEN, 0),
        ("tomas", StatusCode::NOT_FOUND, 0),
        ("nadia", StatusCode::NOT_FOUND, 0),
        ("jordan", StatusCode::NOT_FOUND, 0),
    ] {
        let cookie = login(&app, name).await;
        assert_eq!(get(&app, &cookie, &path).await.0, expected, "{name}");
        if name != "nadia" {
            let calls = calls(&app, &cookie).await;
            let recorded = calls.iter().filter(|call| call["recorded"] == true).count();
            assert_eq!(recorded, listed, "{name}");
        }
    }
    let cookie = login(&app, "elena").await;
    let (_, access) = get(&app, &cookie, "/api/recording-access").await;
    let access: Vec<_> = access
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["person"].as_str().unwrap(),
                &row["allowed"],
                &row["voicemail"],
            )
        })
        .collect();
    assert_eq!(
        access,
        [
            ("Lucía Ferrer", &json!(false), &json!(false)),
            ("Marcos Vidal", &json!(true), &json!(false)),
            ("Elena Duarte", &json!(true), &json!(false)),
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
}
