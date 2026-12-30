//! Lo que anota la centralita llega a las llamadas y a la bandeja una sola vez.

mod common;

use std::path::{Path, PathBuf};

use axum::{Router, http::StatusCode};
use common::{get, login, post};
use rc_connect::{
    audio::{AudioKey, Store},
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

fn store(dir: &Path) -> Store {
    Store {
        dir: dir.into(),
        key: AudioKey::parse(&"0a".repeat(32)).unwrap(),
        days: 90,
    }
}

/// Como si el archivo llevara ese tiempo sin cambiar.
fn age(path: &Path, seconds: u64) {
    let file = std::fs::File::options().append(true).open(path).unwrap();
    let time = std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
    file.set_modified(time).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

async fn pbx(pool: &PgPool, name: &str) -> Pbx {
    let dir = std::env::temp_dir().join(format!("rc-connect-{}-{name}", std::process::id()));
    for part in ["eventos", "mensajes", "grabaciones"] {
        std::fs::create_dir_all(dir.join(part)).unwrap();
    }
    seed::ensure_seeded(pool).await.unwrap();
    let voice = Voice {
        store: store(&dir),
        ws_url: "ws://127.0.0.1:8090/ws".into(),
        turn_url: "turn:127.0.0.1:3480".into(),
        password: "x".into(),
        secret: "secreto-de-prueba".into(),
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
    // Cada persona recibe la clave de su puesto y de ningún otro; la del repetidor de audio es aparte.
    let mut keys = Vec::new();
    for name in ["lucia", "marcos", "tomas"] {
        let cookie = login(&app, name).await;
        let (_, body) = get(&app, &cookie, "/api/phone").await;
        let account = &body["phone"]["account"];
        assert_eq!(account["turn_password"], "x");
        assert_ne!(account["password"], "x");
        keys.push(account["password"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        keys[0],
        rc_connect::voice::phone_key("secreto-de-prueba", "101")
    );
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 3);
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
    let (_, access) = get(&app, &owner, "/api/activity?kind=listen").await;
    let access = access["entries"].as_array().unwrap();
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
    let (_, access) = get(&app, &cookie, "/api/activity?kind=listen").await;
    let access: Vec<_> = access["entries"]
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

/// Una llamada con mensaje de voz, hecha en este momento.
fn voicemail_now(call: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    ["started|0", "ringing|1", "voicemail|1", "ended|1"]
        .iter()
        .map(|step| format!("{now}.000000|{{\"extra\":\"{step}|{call}|8001|+17135550100\"}}\n"))
        .collect()
}

#[sqlx::test]
async fn el_audio_se_cifra_al_acabar_y_se_sigue_oyendo(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "cifrado").await;
    let store = store(&dir);
    let text = voicemail_now("9.1");
    let folder = dir.join("mensajes");
    let audio = folder.join("9.1.wav");
    std::fs::write(&audio, "una voz inventada").unwrap();
    age(&audio, 30);

    // A mitad de la llamada no se toca.
    std::fs::write(&log, text.lines().next().unwrap().to_owned() + "\n").unwrap();
    catch_up(&pool, &log).await.unwrap();
    store.tidy(&pool).await.unwrap();
    assert_eq!(names(&folder), ["9.1.wav"]);

    std::fs::write(&log, &text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    store.tidy(&pool).await.unwrap();
    assert_eq!(names(&folder), ["9.1.cifrado"]);
    let saved = std::fs::read(folder.join("9.1.cifrado")).unwrap();
    assert!(!saved.windows(3).any(|part| part == b"voz"));
    assert_eq!(
        store.load("mensajes", "9.1").await.unwrap(),
        b"una voz inventada"
    );
    let cookie = login(&app, "lucia").await;
    let id = calls(&app, &cookie).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/api/calls/{id}/voicemail");
    assert_eq!(get(&app, &cookie, &path).await.0, StatusCode::OK);

    // Pasado el plazo se borra, aunque la llamada siga en la lista.
    Store {
        days: 1,
        ..store.clone()
    }
    .tidy(&pool)
    .await
    .unwrap();
    assert_eq!(names(&folder), ["9.1.cifrado"]);
    sqlx::query("UPDATE voice_calls SET shift = shift + interval '2 days'")
        .execute(&pool)
        .await
        .unwrap();
    age(&folder.join("9.1.cifrado"), 30);
    Store { days: 1, ..store }.tidy(&pool).await.unwrap();
    assert_eq!(names(&folder), Vec::<String>::new());
    assert_eq!(get(&app, &cookie, &path).await.0, StatusCode::NOT_FOUND);
    assert_eq!(calls(&app, &cookie).await.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn se_borran_los_audios_vacios_y_los_que_no_son_de_ninguna_llamada(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "sobras").await;
    let store = store(&dir);
    std::fs::write(&log, voicemail_now("9.2")).unwrap();
    catch_up(&pool, &log).await.unwrap();
    for (file, seconds) in [
        // Contestó el buzón: en la grabación no hay nadie.
        ("grabaciones/9.2.wav", 30),
        ("mensajes/9.2.wav", 30),
        // Recién escrito: quizá la centralita no ha terminado.
        ("grabaciones/9.3.wav", 0),
        ("mensajes/9.3.wav", 60 * 60),
        ("mensajes/9.4.wav", 25 * 60 * 60),
        ("mensajes/9.4.cifrado", 25 * 60 * 60),
    ] {
        std::fs::write(dir.join(file), "audio").unwrap();
        age(&dir.join(file), seconds);
    }
    store.tidy(&pool).await.unwrap();
    assert_eq!(names(&dir.join("grabaciones")), ["9.3.wav"]);
    assert_eq!(names(&dir.join("mensajes")), ["9.2.cifrado", "9.3.wav"]);

    post(&app, "", "/api/demo/reset", Value::Null).await;
    assert_eq!(names(&dir.join("grabaciones")), Vec::<String>::new());
    assert_eq!(names(&dir.join("mensajes")), Vec::<String>::new());
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn lo_ya_leido_de_la_centralita_se_borra_sin_perder_llamadas(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "borrado").await;
    let folder = dir.join("eventos");
    let missed = |call| lines(call, &[(0, "started|0"), (0, "ringing|1"), (20, "ended|1")]);
    std::fs::write(&log, missed("10.1")).unwrap();
    while !catch_up(&pool, &log).await.unwrap() {}
    // Acaba de haber una llamada: todavía no.
    assert_eq!(names(&folder), ["eventos.csv"]);

    age(&log, 120);
    assert!(catch_up(&pool, &log).await.unwrap());
    assert_eq!(names(&folder), ["eventos.leido"]);
    // Una línea entró justo al apartarlo, y otra llamada ya está en el archivo nuevo.
    let aside = log.with_extension("leido");
    let text = std::fs::read_to_string(&aside).unwrap() + &missed("10.2");
    std::fs::write(&aside, text).unwrap();
    std::fs::write(&log, missed("10.3")).unwrap();
    while !catch_up(&pool, &log).await.unwrap() {}
    assert_eq!(names(&folder), ["eventos.csv"]);
    let cookie = login(&app, "lucia").await;
    assert_eq!(calls(&app, &cookie).await.len(), 3);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn el_registro_de_escuchas_sobrevive_a_la_llamada_y_al_contacto(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "registro").await;
    std::fs::write(&log, voicemail_now("11.1")).unwrap();
    std::fs::write(dir.join("mensajes/11.1.wav"), "audio").unwrap();
    catch_up(&pool, &log).await.unwrap();
    let cookie = login(&app, "lucia").await;
    let id = calls(&app, &cookie).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    get(&app, &cookie, &format!("/api/calls/{id}/voicemail")).await;
    sqlx::query("DELETE FROM contacts WHERE name = 'Ana Ejemplo'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM calls")
        .execute(&pool)
        .await
        .unwrap();

    let owner = login(&app, "elena").await;
    let (_, access) = get(&app, &owner, "/api/activity?kind=listen").await;
    let access = access["entries"].as_array().unwrap();
    assert_eq!(access.len(), 1);
    assert_eq!(
        (
            &access[0]["person"],
            &access[0]["location"],
            &access[0]["contact"]
        ),
        (
            &json!("Lucía Ferrer"),
            &json!("Clínica Jacaranda"),
            &Value::Null
        )
    );
    // Tampoco se puede borrar la sede sin decidir antes qué se hace con su registro.
    let deleted = sqlx::query("DELETE FROM organizations")
        .execute(&pool)
        .await;
    assert!(deleted.is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn se_sabe_quien_contesto_cada_tramo(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "quien").await;
    let answer = |second: u32, leg: u8, call: &str, extension: &str| {
        let at = 1_797_440_500 + second;
        format!("{at}.000000|{{\"extra\":\"ANSWER|{leg}|{call}|8001|{extension}\"}}\n")
    };
    let text = lines("1.1", &[(0, "started|0"), (0, "ringing|1")])
        + &answer(5, 1, "1.1", "101")
        + &lines("1.1", &[(30, "ringing|2")])
        + &answer(35, 2, "1.1", "102")
        + &lines("1.1", &[(60, "ended|2")])
        // Una extensión que no es de nadie: contestada, pero sin nombre.
        + &lines("2.1", &[(70, "started|0"), (70, "ringing|1")])
        + &answer(75, 1, "2.1", "199")
        + &lines("2.1", &[(80, "ended|1")]);
    std::fs::write(&log, &text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    // Leerlo otra vez no cambia nada, aunque la extensión ya sea de otra persona.
    sqlx::raw_sql(
        "UPDATE voice_log SET position = 0;
         UPDATE users SET extension = NULL WHERE extension = '101';
         UPDATE users SET extension = '101' WHERE email = 'nadia@demo.example';",
    )
    .execute(&pool)
    .await
    .unwrap();
    catch_up(&pool, &log).await.unwrap();

    let cookie = login(&app, "lucia").await;
    let calls = calls(&app, &cookie).await;
    let people: Vec<_> = calls.iter().map(|call| &call["answered_by"]).collect();
    assert_eq!(
        people,
        [&json!([]), &json!(["Lucía Ferrer", "Marcos Vidal"])]
    );
    assert!(calls.iter().all(|call| call["outcome"] == "answered"));
    let path = format!("/api/calls/{}", calls[1]["id"].as_str().unwrap());
    let (_, detail) = get(&app, &cookie, &path).await;
    assert_eq!(
        detail["answers"],
        json!([
            { "leg": 1, "person": "Lucía Ferrer" },
            { "leg": 2, "person": "Marcos Vidal" },
        ])
    );
    assert_eq!(detail["campaign"], "Google Ads");
    // Buscar por una persona encuentra las llamadas que contestó.
    let marcos = login(&app, "marcos").await;
    let person: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE email = 'marcos@demo.example'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (_, found) = get(
        &app,
        &marcos,
        &format!("/api/activity?kind=call&person={person}"),
    )
    .await;
    let found = found["entries"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0]["answered_by"],
        json!(["Lucía Ferrer", "Marcos Vidal"])
    );
    // El paciente sigue siendo quien llamó, no la extensión.
    assert!(calls.iter().all(|call| call["contact"] == "Ana Ejemplo"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// La llamada que alguien contesta desde su extensión.
fn answer(call: &str, second: u32, extension: &str) -> String {
    let at = 1_797_440_500 + second;
    format!("{at}.000000|{{\"extra\":\"ANSWER|1|{call}|8001|{extension}\"}}\n")
}

#[sqlx::test]
async fn contestar_a_quien_tenia_una_llamada_pendiente_sin_dueno_es_tomarla(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "contestar").await;
    let lucia = login(&app, "lucia").await;
    let marcos = login(&app, "marcos").await;
    // Ana llama y nadie contesta: queda una llamada por devolver, sin dueño.
    let missed = lines(
        "1.1",
        &[
            (0, "started|0"),
            (0, "ringing|1"),
            (20, "NOANSWER|1"),
            (25, "ended|1"),
        ],
    );
    std::fs::write(&log, &missed).unwrap();
    catch_up(&pool, &log).await.unwrap();
    let task_of = async |cookie: &str| {
        let (_, list) = get(&app, cookie, "/api/tasks").await;
        assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
        list["tasks"][0].clone()
    };
    let task = task_of(&lucia).await;
    assert_eq!(
        (&task["assignee"], &task["in_call_with"]),
        (&Value::Null, &Value::Null)
    );
    let path = format!("/api/tasks/{}", task["call_id"].as_str().unwrap());

    // Vuelve a llamar y Lucía contesta: la llamada pendiente ya es suya, y se ve que está hablando.
    let talking = missed.clone()
        + &lines("2.1", &[(100, "started|0"), (100, "ringing|1")])
        + &answer("2.1", 105, "101");
    std::fs::write(&log, &talking).unwrap();
    catch_up(&pool, &log).await.unwrap();
    // Leerlo otra vez no la toma dos veces.
    sqlx::query("UPDATE voice_log SET position = 0")
        .execute(&pool)
        .await
        .unwrap();
    catch_up(&pool, &log).await.unwrap();
    let mine = task_of(&lucia).await;
    assert_eq!(
        (
            &mine["assignee"],
            &mine["mine"],
            &mine["in_call_with"],
            &mine["in_call_mine"]
        ),
        (
            &json!("Lucía Ferrer"),
            &json!(true),
            &json!("Lucía Ferrer"),
            &json!(true)
        )
    );
    let theirs = task_of(&marcos).await;
    assert_eq!(
        (
            &theirs["mine"],
            &theirs["in_call_with"],
            &theirs["in_call_mine"]
        ),
        (&json!(false), &json!("Lucía Ferrer"), &json!(false))
    );
    // Queda anotado como si hubiera pulsado «Tomar», una sola vez.
    let (_, detail) = get(&app, &lucia, &path).await;
    let claims: Vec<_> = detail["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["change"]["action"] == "claim")
        .map(|event| &event["person"])
        .collect();
    assert_eq!(claims, [&json!("Lucía Ferrer")]);
    let (_, activity) = get(&app, &marcos, "/api/activity?kind=task").await;
    let taken = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["change"]["action"] == "claim")
        .count();
    assert_eq!(taken, 1);

    // Al colgar sigue abierta y sigue siendo suya: falta anotar cómo fue.
    let ended = talking.clone() + &lines("2.1", &[(160, "ended|1")]);
    std::fs::write(&log, &ended).unwrap();
    catch_up(&pool, &log).await.unwrap();
    let after = task_of(&lucia).await;
    assert_eq!(
        (&after["assignee"], &after["in_call_with"], &after["status"]),
        (&json!("Lucía Ferrer"), &Value::Null, &json!("open"))
    );

    // Si ya es de otra persona, contestar no la cambia de manos.
    let act = format!("{path}/actions");
    assert_eq!(
        post(&app, &lucia, &act, json!({ "action": "release" }))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, &marcos, &act, json!({ "action": "claim" }))
            .await
            .0,
        StatusCode::OK
    );
    let again = ended
        + &lines("3.1", &[(200, "started|0"), (200, "ringing|1")])
        + &answer("3.1", 205, "101");
    std::fs::write(&log, &again).unwrap();
    catch_up(&pool, &log).await.unwrap();
    let kept = task_of(&lucia).await;
    assert_eq!(
        (
            &kept["assignee"],
            &kept["mine"],
            &kept["in_call_with"],
            &kept["in_call_mine"]
        ),
        (
            &json!("Marcos Vidal"),
            &json!(false),
            &json!("Lucía Ferrer"),
            &json!(true)
        )
    );
    std::fs::remove_dir_all(dir).unwrap();
}

fn outbound(call: &str, second: u32, step: &str, extension: &str, phone: &str) -> String {
    let at = 1_797_440_500 + second;
    format!("{at}.000000|{{\"extra\":\"out-{step}|{call}|8001|{extension}|{phone}\"}}\n")
}

#[sqlx::test]
async fn las_llamadas_salientes_quedan_en_el_historial_y_no_cuentan_como_recibidas(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "salientes").await;
    // Ana llama y nadie contesta: queda por devolver.
    let mut text = lines(
        "8.1",
        &[
            (0, "started|0"),
            (0, "ringing|1"),
            (20, "NOANSWER|1"),
            (21, "ended|1"),
        ],
    );
    // Lucía la llama dos veces: no contesta, y después hablan 45 segundos.
    for (call, steps) in [
        ("8.2", &[("started", 30), ("ended", 50)][..]),
        (
            "8.3",
            &[("started", 60), ("answered", 70), ("ended", 115)][..],
        ),
    ] {
        for (step, second) in steps {
            text += &outbound(call, *second, step, "101", "+17135550100");
        }
    }
    // A un teléfono que no es de nadie, y una que sigue en curso: no salen en la ficha de Ana.
    text += &outbound("8.4", 120, "started", "101", "+17135559999");
    text += &outbound("8.4", 125, "ended", "101", "+17135559999");
    text += &outbound("8.5", 130, "started", "101", "+17135550100");
    // En la demo, cada llamada empieza a la hora del reloj de la demo: justo donde acabó la anterior.
    // Leerlo dos veces no cambia nada.
    for _ in 0..2 {
        std::fs::write(&log, &text).unwrap();
        sqlx::query("UPDATE voice_log SET position = 0")
            .execute(&pool)
            .await
            .unwrap();
        catch_up(&pool, &log).await.unwrap();
    }

    let cookie = login(&app, "lucia").await;
    assert_eq!(calls(&app, &cookie).await.len(), 1);
    let (_, list) = get(&app, &cookie, "/api/tasks").await;
    let id = list["tasks"][0]["call_id"].as_str().unwrap();
    let (_, detail) = get(&app, &cookie, &format!("/api/tasks/{id}")).await;
    assert_eq!(
        detail["outbound_calls"],
        json!([
            { "at": "2026-12-16T15:00:41Z", "person": "Lucía Ferrer", "seconds": 45 },
            { "at": "2026-12-16T15:00:21Z", "person": "Lucía Ferrer", "seconds": null },
        ])
    );

    // Si la centralita se reinicia, la que estaba en curso se da por terminada.
    text += "1797440640.000000|{\"extra\":\"restarted\"}\n";
    std::fs::write(&log, &text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    let (_, detail) = get(&app, &cookie, &format!("/api/tasks/{id}")).await;
    assert_eq!(detail["outbound_calls"].as_array().unwrap().len(), 3);
    assert_eq!(detail["outbound_calls"][0]["seconds"], json!(null));

    // Otra clínica no la ve.
    let cookie = login(&app, "tomas").await;
    let (status, _) = get(&app, &cookie, &format!("/api/tasks/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn el_buzon_avisa_por_correo_una_vez_y_la_ficha_ofrece_los_audios(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "aviso").await;
    let message = [
        (0, "started|0"),
        (0, "ringing|1"),
        (20, "NOANSWER|1"),
        (40, "voicemail|1"),
        // La centralita lo repite: el aviso no.
        (40, "voicemail|1"),
        (40, "ended|1"),
    ];
    let talk = [
        (100, "started|0"),
        (105, "ringing|1"),
        (109, "ANSWER|1"),
        (130, "recorded|1"),
        (130, "ended|1"),
    ];
    std::fs::write(&log, lines("12.1", &message) + &lines("12.2", &talk)).unwrap();
    catch_up(&pool, &log).await.unwrap();

    let (_, emails) = get(&app, "", "/api/demo/emails").await;
    let emails = emails.as_array().unwrap();
    assert_eq!(emails.len(), 1);
    assert_eq!(
        (&emails[0]["recipient"], &emails[0]["subject"]),
        (
            &json!("recepcion@demo.example"),
            &json!("Mensaje de voz nuevo en Clínica Jacaranda")
        )
    );
    // Ni quién llamó ni nada del paciente.
    let text = emails[0].to_string();
    assert!(!text.contains("Ana") && !text.contains("5550100"));

    let ana: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM contacts WHERE phone = '+17135550100'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let path = format!("/api/contacts/{ana}/events");
    // Lucía no tiene permiso para oír conversaciones; Marcos sí.
    for (name, recording) in [("lucia", false), ("marcos", true)] {
        let cookie = login(&app, name).await;
        let (_, events) = get(&app, &cookie, &path).await;
        let audios: Vec<_> = events
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["kind"] == "call")
            .map(|event| {
                (
                    event["voicemail"].as_bool().unwrap(),
                    event["recording"].as_bool().unwrap(),
                )
            })
            .collect();
        // Lo último arriba: la conversación grabada y, antes, el mensaje.
        assert_eq!(audios, [(false, recording), (true, false)], "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn una_llamada_al_911_avisa_una_vez_a_la_direccion_y_a_quien_supervisa_esa_clinica(
    pool: PgPool,
) {
    let Pbx { app, dir, log } = pbx(&pool, "emergencia").await;
    let line = "1797440500.000000|{\"extra\":\"emergency|13.1|8001|102\"}\n";
    // La centralita lo repite: el aviso no.
    std::fs::write(&log, format!("{line}{line}")).unwrap();
    catch_up(&pool, &log).await.unwrap();

    let expected: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT u.email FROM memberships m
         JOIN users u ON u.id = m.user_id
         JOIN phone_lines p ON p.organization_id = m.organization_id AND p.number = '8001'
         WHERE m.role = 'owner' OR (m.role = 'supervisor' AND m.location_id = p.location_id)
         ORDER BY u.email",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(!expected.is_empty());
    let (_, emails) = get(&app, "", "/api/demo/emails").await;
    let emails = emails.as_array().unwrap();
    let mut recipients: Vec<_> = emails
        .iter()
        .map(|email| email["recipient"].as_str().unwrap().to_owned())
        .collect();
    recipients.sort();
    assert_eq!(recipients, expected);
    for email in emails {
        assert_eq!(email["subject"], "Se llamó al 911 desde Clínica Jacaranda");
        assert!(email["body"].as_str().unwrap().contains("extensión 102"));
    }
    // Quien supervisa otra clínica no recibe nada.
    let other: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM emails e JOIN users u ON u.email = e.recipient
         JOIN memberships m ON m.user_id = u.id
         JOIN phone_lines p ON p.number = '8002' AND p.location_id = m.location_id
         WHERE m.role = 'supervisor'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(other, 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn una_llamada_a_un_numero_de_origen_suena_en_su_clinica_y_queda_con_su_origen(pool: PgPool) {
    let Pbx { app: _, dir, log } = pbx(&pool, "origen").await;
    let steps = [
        (0, "started|0"),
        (0, "ringing|1"),
        (5, "ANSWER|1"),
        (30, "ended|1"),
    ];
    // El número de los anuncios de la segunda clínica.
    let text = lines("13.1", &steps).replace("|8001|", "|+19365550102|");
    std::fs::write(&log, text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    catch_up(&pool, &log).await.unwrap();
    let found: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT l.name, s.source, a.caller, a.status FROM call_sources s
         JOIN calls k ON k.id = s.call_id
         JOIN locations l ON l.id = k.location_id
         JOIN ad_conversions a ON a.call_id = s.call_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        found,
        [(
            "Clínica Magnolia".into(),
            "google_ads".into(),
            Some("+17135550100".into()),
            "pending".into()
        )]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test]
async fn una_llamada_desviada_sigue_siendo_de_la_clinica_a_la_que_se_llamo(pool: PgPool) {
    let Pbx { app, dir, log } = pbx(&pool, "desviada").await;
    let steps = [
        (0, "started|0"),
        (0, "ringing|1"),
        (15, "NOANSWER|1"),
        (15, "forwarded|1"),
        (15, "ringing|2"),
        (20, "ANSWER|2"),
        (50, "ended|2"),
    ];
    // Contesta Tomás, de la otra clínica: su extensión es la 104.
    let text =
        lines("14.1", &steps).replace("ANSWER|2|14.1|8001|+17135550100", "ANSWER|2|14.1|8001|104");
    std::fs::write(&log, text).unwrap();
    catch_up(&pool, &log).await.unwrap();
    let lucia = login(&app, "lucia").await;
    let list = calls(&app, &lucia).await;
    assert_eq!(
        (
            &list[0]["location"],
            &list[0]["outcome"],
            &list[0]["legs"],
            &list[0]["answered_by"]
        ),
        (
            &json!("Clínica Jacaranda"),
            &json!("answered"),
            &json!(2),
            &json!(["Tomás Rey"])
        )
    );
    let (_, detail) = get(
        &app,
        &lucia,
        &format!("/api/calls/{}", list[0]["id"].as_str().unwrap()),
    )
    .await;
    let kinds: Vec<_> = detail["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "started",
            "ringing",
            "not_reached",
            "forwarded",
            "ringing",
            "answered",
            "ended"
        ]
    );
    // En la otra clínica no aparece como suya.
    let tomas = login(&app, "tomas").await;
    assert_eq!(calls(&app, &tomas).await.len(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}
