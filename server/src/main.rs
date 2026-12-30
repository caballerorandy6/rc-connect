use anyhow::{Context, Result};
use rc_connect::{
    MIGRATOR, alerts,
    carriers::{AdsCarrier, FaxCarrier, SmsCarrier},
    config::Config,
    fax, mail, missed, monitoring, people, reports, retention, routes, seed, texting, voice,
};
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
    // Altas que solo hace quien administra el servidor: no tienen pantalla.
    let rest: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let sign_up = match rest.as_slice() {
        ["alta", organization, name, email] => Some(SignUp::Owner {
            organization,
            name,
            email,
        }),
        ["administrador", name, email] => Some(SignUp::Admin { name, email }),
        ["alta" | "administrador", ..] => anyhow::bail!(
            "Uso: rc-connect alta «Empresa» «Nombre y apellido» correo\n     rc-connect administrador «Nombre y apellido» correo"
        ),
        _ => None,
    };
    if let Some(who) = sign_up {
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(sign_up_now(&config.database_url, who));
    }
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

enum SignUp<'a> {
    /// Una empresa y su primera cuenta de dirección.
    Owner {
        organization: &'a str,
        name: &'a str,
        email: &'a str,
    },
    /// Quien administra el servicio.
    Admin { name: &'a str, email: &'a str },
}

/// Crea la cuenta y enseña una sola vez su contraseña temporal.
async fn sign_up_now(database_url: &str, who: SignUp<'_>) -> Result<()> {
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(database_url)
        .await
        .context("no se pudo conectar con la base de datos")?;
    MIGRATOR
        .run(&pool)
        .await
        .context("fallaron las migraciones")?;
    let (email, password) = match who {
        SignUp::Owner {
            organization,
            name,
            email,
        } => (
            email,
            people::first_owner(&pool, organization, name, email).await?,
        ),
        SignUp::Admin { name, email } => (email, people::platform_admin(&pool, name, email).await?),
    };
    println!("Cuenta creada. Contraseña temporal de {email}: {password}");
    println!("Al entrar tendrá que poner la suya. Esta no se vuelve a mostrar.");
    Ok(())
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

    if let Some(url) = config.app_url {
        alerts::set_app_url(url);
    }
    tokio::spawn(reports::follow(pool.clone()));
    tokio::spawn(retention::follow(pool.clone()));
    if let Some(sender) = config.mail {
        tokio::spawn(mail::follow(pool.clone(), sender));
    }
    if let Some(voice) = &config.voice {
        tokio::spawn(voice::follow(
            pool.clone(),
            voice.store.clone(),
            AdsCarrier::Demo,
        ));
        tokio::spawn(voice::share_hours(pool.clone(), voice.store.dir.clone()));
    }

    let fax_carrier = config
        .fax
        .map_or(FaxCarrier::Demo, |faxage| FaxCarrier::Faxage(faxage.into()));
    if let (FaxCarrier::Faxage(_), Some(voice)) = (&fax_carrier, &config.voice) {
        tokio::spawn(fax::follow(
            pool.clone(),
            fax::FaxService {
                key: voice.store.key.clone(),
                carrier: fax_carrier.clone(),
            },
        ));
    }

    let sms_carrier = config
        .sms
        .map_or(SmsCarrier::Demo, |aws| SmsCarrier::Aws(aws.into()));
    tokio::spawn(texting::follow(pool.clone(), sms_carrier.clone()));
    tokio::spawn(missed::follow(pool.clone(), sms_carrier.clone()));

    let listener = TcpListener::bind(config.bind_addr).await?;
    tracing::info!(address = %config.bind_addr, demo = config.demo_mode, "RC Connect listo");
    axum::serve(
        listener,
        routes::app_with(
            pool,
            config.demo_mode,
            config.voice,
            config.sentry_web,
            &config.web_dir,
            fax_carrier,
            sms_carrier,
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
