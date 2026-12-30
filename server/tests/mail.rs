//! El envío de los avisos por correo, contra un servidor de correo de mentira.

mod common;

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::{demo, send};
use rc_connect::{
    audio::AudioKey,
    mail::{Sender, send_pending},
};
use sqlx::PgPool;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

/// Acepta todo lo que le mandan y guarda el texto de cada correo.
async fn post_office() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("smtp://{}", listener.local_addr().unwrap());
    let received = Arc::new(Mutex::new(Vec::new()));
    let kept = received.clone();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let kept = kept.clone();
            tokio::spawn(async move {
                let (read, mut write) = socket.into_split();
                let mut lines = BufReader::new(read).lines();
                write.write_all(b"220 correo de prueba\r\n").await.unwrap();
                let mut letter: Option<String> = None;
                while let Ok(Some(line)) = lines.next_line().await {
                    let answer = match &mut letter {
                        Some(text) if line == "." => {
                            kept.lock().unwrap().push(std::mem::take(text));
                            letter = None;
                            "250 recibido"
                        }
                        Some(text) => {
                            text.push_str(&line);
                            text.push('\n');
                            continue;
                        }
                        None if line.starts_with("DATA") => {
                            letter = Some(String::new());
                            "354 adelante"
                        }
                        None if line.starts_with("QUIT") => "221 adiós",
                        None => "250 vale",
                    };
                    if write
                        .write_all(format!("{answer}\r\n").as_bytes())
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
    });
    (url, received)
}

async fn queue(pool: &PgPool, recipient: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO emails (organization_id, recipient, subject, body, at)
         SELECT id, $1, 'Aviso de prueba', 'Hay algo que mirar.', now() FROM organizations LIMIT 1
         RETURNING id",
    )
    .bind(recipient)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn state(pool: &PgPool, id: i64) -> (bool, i32) {
    sqlx::query_as("SELECT sent_at IS NOT NULL, attempts FROM emails WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn un_aviso_sale_una_sola_vez_y_los_de_la_demo_no_salen(pool: PgPool) {
    let _app = demo(&pool).await;
    let (url, received) = post_office().await;
    let sender = Sender::new(&url, "RC Connect <avisos@servicio.example>", None).unwrap();

    // Mientras la empresa sea la de la demo, no sale nada.
    let id = queue(&pool, "direccion@clinica.example").await;
    assert_eq!(send_pending(&pool, &sender).await.unwrap(), 0);
    assert!(received.lock().unwrap().is_empty());

    sqlx::query("UPDATE organizations SET is_demo = false")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(send_pending(&pool, &sender).await.unwrap(), 1);
    assert_eq!(send_pending(&pool, &sender).await.unwrap(), 0);
    assert_eq!(state(&pool, id).await, (true, 0));
    let letters = received.lock().unwrap().clone();
    assert_eq!(letters.len(), 1);
    for part in [
        "To: direccion@clinica.example",
        "avisos@servicio.example",
        "Subject: Aviso de prueba",
        "Hay algo que mirar.",
    ] {
        assert!(letters[0].contains(part), "{part}: {}", letters[0]);
    }

    // Uno que lleva más de un día esperando ya no se envía.
    let old = queue(&pool, "direccion@clinica.example").await;
    sqlx::query("UPDATE emails SET queued_at = now() - interval '2 days' WHERE id = $1")
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(send_pending(&pool, &sender).await.unwrap(), 0);
}

#[sqlx::test]
async fn si_el_correo_no_sale_se_anota_el_intento_y_se_espera_antes_del_siguiente(pool: PgPool) {
    let _app = demo(&pool).await;
    sqlx::query("UPDATE organizations SET is_demo = false")
        .execute(&pool)
        .await
        .unwrap();
    // Un puerto en el que no escucha nadie.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("smtp://{}", closed.local_addr().unwrap());
    drop(closed);
    let sender = Sender::new(&url, "avisos@servicio.example", None).unwrap();
    let id = queue(&pool, "direccion@clinica.example").await;
    for _ in 0..2 {
        assert_eq!(send_pending(&pool, &sender).await.unwrap(), 0);
    }
    assert_eq!(state(&pool, id).await, (false, 1));

    // Cuando el servidor de correo vuelve y ha pasado el rato, sale.
    let (url, received) = post_office().await;
    let sender = Sender::new(&url, "avisos@servicio.example", None).unwrap();
    sqlx::query("UPDATE emails SET tried_at = now() - interval '6 minutes' WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(send_pending(&pool, &sender).await.unwrap(), 1);
    assert_eq!(received.lock().unwrap().len(), 1);
    assert_eq!(state(&pool, id).await, (true, 1));
}

#[sqlx::test]
async fn el_fax_va_adjunto_solo_si_la_clinica_lo_ha_pedido(pool: PgPool) {
    let app = demo(&pool).await;
    let arrive = async || {
        let (status, ..) = send(&app, "", "POST", "/api/demo/faxes", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    };
    // El primero llega con la opción apagada; el segundo, a otra clínica que la tiene encendida.
    sqlx::query("UPDATE locations SET fax_attach = false")
        .execute(&pool)
        .await
        .unwrap();
    arrive().await;
    sqlx::query("UPDATE locations SET fax_attach = true, fax_email = 'fax@clinica.example'")
        .execute(&pool)
        .await
        .unwrap();
    arrive().await;
    sqlx::query("UPDATE organizations SET is_demo = false")
        .execute(&pool)
        .await
        .unwrap();

    // Sin la clave que abre los documentos, el que promete el adjunto no sale; el otro sí.
    let (url, received) = post_office().await;
    let blind = Sender::new(&url, "avisos@servicio.example", None).unwrap();
    assert_eq!(send_pending(&pool, &blind).await.unwrap(), 1);
    assert!(!received.lock().unwrap()[0].contains("fax.pdf"));

    sqlx::query("UPDATE emails SET tried_at = NULL")
        .execute(&pool)
        .await
        .unwrap();
    let sender = Sender::new(&url, "avisos@servicio.example", Some(AudioKey::demo())).unwrap();
    assert_eq!(send_pending(&pool, &sender).await.unwrap(), 1);
    let letters = received.lock().unwrap().clone();
    assert_eq!(letters.len(), 2);
    for part in ["To: fax@clinica.example", "fax.pdf", "application/pdf"] {
        assert!(letters[1].contains(part), "{part}");
    }
}
