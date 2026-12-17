//! Avisos de errores a Sentry. Sin clave configurada no se envía nada.
//!
//! Solo sale lo técnico: qué falló, en qué ruta y en qué parte del programa. Se copia lo permitido
//! en vez de borrar lo prohibido, para que un dato nuevo no se escape por olvido.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::{MatchedPath, Request},
    middleware::Next,
    response::Response,
};
use sentry::{
    ClientInitGuard, ClientOptions,
    protocol::{Event, Exception, Frame, Stacktrace},
    types::Dsn,
};

/// Un fallo repetido avisa una vez en este tiempo: la bandeja pregunta cada tres segundos.
const QUIET: Duration = Duration::from_secs(600);

/// Va con la respuesta para avisar después con la ruta, que aquí todavía no se conoce.
#[derive(Clone)]
pub struct Fault(pub String);

pub fn start(dsn: &Dsn, demo_mode: bool) -> ClientInitGuard {
    sentry::init(options().dsn(&dsn.to_string()).environment(if demo_mode {
        "demo"
    } else {
        "production"
    }))
}

pub fn options() -> ClientOptions {
    ClientOptions::new()
        .release(concat!("rc-connect@", env!("CARGO_PKG_VERSION")))
        .send_default_pii(false)
        .max_breadcrumbs(0)
        .before_send(|event| Some(only_technical(event)))
}

fn only_technical(event: Event<'static>) -> Event<'static> {
    Event {
        event_id: event.event_id,
        level: event.level,
        fingerprint: event.fingerprint,
        transaction: event.transaction,
        platform: event.platform,
        timestamp: event.timestamp,
        release: event.release,
        environment: event.environment,
        sdk: event.sdk,
        // El texto del error se queda fuera: puede citar un teléfono o un nombre.
        exception: event
            .exception
            .into_iter()
            .map(|exception| Exception {
                ty: exception.ty,
                stacktrace: exception.stacktrace.map(|stack| Stacktrace {
                    frames: stack.frames.into_iter().map(only_place).collect(),
                    ..Stacktrace::default()
                }),
                ..Exception::default()
            })
            .collect::<Vec<_>>()
            .into(),
        ..Event::default()
    }
}

fn only_place(frame: Frame) -> Frame {
    Frame {
        function: frame.function,
        module: frame.module,
        filename: frame.filename,
        lineno: frame.lineno,
        colno: frame.colno,
        in_app: frame.in_app,
        ..Frame::default()
    }
}

/// Qué falló, sin el detalle: los mensajes de la base de datos repiten los valores guardados.
pub fn name_of(error: &anyhow::Error) -> String {
    error
        .downcast_ref()
        .map_or_else(|| "Interno".into(), name_of_database)
}

pub fn name_of_database(error: &sqlx::Error) -> String {
    match error {
        sqlx::Error::Database(error) => {
            let code = error.code().unwrap_or_default();
            let constraint = error.constraint().unwrap_or_default();
            format!("BaseDeDatos {code} {constraint}").trim_end().into()
        }
        sqlx::Error::PoolTimedOut => "BaseDeDatos sin conexiones libres".into(),
        sqlx::Error::PoolClosed => "BaseDeDatos cerrada".into(),
        sqlx::Error::Io(_) => "BaseDeDatos sin conexión".into(),
        sqlx::Error::RowNotFound => "BaseDeDatos sin filas".into(),
        sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => {
            "BaseDeDatos con un valor inesperado".into()
        }
        _ => "BaseDeDatos".into(),
    }
}

/// Avisa de un fallo. Los dos textos tienen que ser fijos, nunca datos de una persona.
pub fn report(place: &str, fault: &str) {
    if !sentry::Hub::current()
        .client()
        .is_some_and(|client| client.is_enabled())
    {
        return;
    }
    static LAST: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);
    let now = Instant::now();
    {
        let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let key = format!("{place} {fault}");
        if last.get(&key).is_some_and(|at| now - *at < QUIET) {
            return;
        }
        last.insert(key, now);
    }
    sentry::capture_event(Event {
        level: sentry::Level::Error,
        transaction: Some(place.to_owned()),
        fingerprint: vec![place.to_owned().into(), fault.to_owned().into()].into(),
        exception: vec![Exception {
            ty: fault.to_owned(),
            ..Exception::default()
        }]
        .into(),
        ..Event::default()
    });
}

/// Usa la ruta como está escrita en el programa («/api/tasks/{id}»), no la dirección que se pidió.
pub async fn watch(request: Request, next: Next) -> Response {
    let place = format!(
        "{} {}",
        request.method(),
        request
            .extensions()
            .get::<MatchedPath>()
            .map_or("otra", MatchedPath::as_str)
    );
    let response = next.run(request).await;
    if let Some(Fault(fault)) = response.extensions().get() {
        report(&place, fault);
    }
    response
}
