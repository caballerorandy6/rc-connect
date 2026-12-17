use anyhow::{Context, Result};
use rc_connect::{MIGRATOR, config::Config, monitoring, routes, seed, voice};
use sqlx::postgres::PgPoolOptions;
use tokio::{net::TcpListener, signal};
use tracing_subscriber::EnvFilter;

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        println!("{}", routes::openapi_json()?);
        return Ok(());
    }

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config = Config::from_env()?;
    // Antes que los hilos del servidor, para que todos avisen. Al salir espera lo pendiente.
    let _guard = config
        .sentry
        .as_ref()
        .map(|dsn| monitoring::start(dsn, config.demo_mode));
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(serve(config))
}

async fn serve(config: Config) -> Result<()> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
        .context("no se pudo conectar con la base de datos")?;
    MIGRATOR
        .run(&pool)
        .await
        .context("fallaron las migraciones")?;
    if config.demo_mode {
        seed::ensure_seeded(&pool).await?;
    }

    if let Some(voice) = &config.voice {
        tokio::spawn(voice::follow(pool.clone(), voice.store.clone()));
        tokio::spawn(voice::share_hours(pool.clone(), voice.store.dir.clone()));
    }

    let listener = TcpListener::bind(config.bind_addr).await?;
    tracing::info!(address = %config.bind_addr, demo = config.demo_mode, "RC Connect listo");
    axum::serve(
        listener,
        routes::app(
            pool,
            config.demo_mode,
            config.voice,
            config.sentry_web,
            &config.web_dir,
        ),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let mut terminate = signal::unix::signal(signal::unix::SignalKind::terminate())
        .expect("no se pudo escuchar la señal de parada");
    tokio::select! {
        _ = signal::ctrl_c() => {},
        _ = terminate.recv() => {},
    }
}
