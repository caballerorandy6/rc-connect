use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use sentry::types::Dsn;

use crate::{
    audio::{AudioKey, Store},
    awssms::AwsSms,
    faxage::Faxage,
    mail,
    voice::Voice,
};

pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    pub demo_mode: bool,
    pub web_dir: PathBuf,
    pub voice: Option<Voice>,
    /// Adónde avisan de sus errores el servidor y la web. Sin ellas no se envía nada.
    pub sentry: Option<Dsn>,
    pub sentry_web: Option<Dsn>,
    /// La cuenta de correo por la que salen los avisos. Sin ella no sale ninguno.
    pub mail: Option<mail::Sender>,
    /// La cuenta del proveedor de fax. Sin ella no sale ni entra ningún fax de verdad.
    pub fax: Option<Faxage>,
    /// La cola de AWS por la que entran los mensajes de texto. Sin ella no sale ni entra ninguno de verdad.
    pub sms: Option<AwsSms>,
    /// La dirección pública de la aplicación, para los enlaces de los avisos. Sin ella no llevan enlace.
    pub app_url: Option<String>,
}

fn dsn(name: &str) -> Result<Option<Dsn>> {
    match env::var(name) {
        Ok(text) if !text.is_empty() => {
            let dsn = text
                .parse()
                .with_context(|| format!("{name} no es válida"))?;
            Ok(Some(dsn))
        }
        _ => Ok(None),
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            database_url: env::var("DATABASE_URL").context("falta DATABASE_URL")?,
            bind_addr: env::var("BIND_ADDR")
                .unwrap_or_else(|_| "127.0.0.1:4000".into())
                .parse()
                .context("BIND_ADDR no es válida")?,
            demo_mode: match env::var("DEMO_MODE").as_deref() {
                Ok("true") => true,
                Ok("false") | Err(_) => false,
                Ok(other) => bail!("DEMO_MODE debe ser true o false, no {other:?}"),
            },
            web_dir: env::var("WEB_DIR")
                .unwrap_or_else(|_| "../web/dist".into())
                .into(),
            voice: match env::var("VOICE_DIR") {
                Ok(dir) => Some(Voice {
                    store: Store {
                        dir: dir.into(),
                        key: AudioKey::parse(&env::var("AUDIO_KEY").context("falta AUDIO_KEY")?)?,
                        days: match env::var("AUDIO_DAYS") {
                            Ok(days) => days
                                .parse()
                                .ok()
                                .filter(|days| *days > 0)
                                .context("AUDIO_DAYS debe ser un número de días")?,
                            Err(_) => 90,
                        },
                    },
                    ws_url: env::var("VOICE_WS_URL").context("falta VOICE_WS_URL")?,
                    turn_url: env::var("VOICE_TURN_URL").context("falta VOICE_TURN_URL")?,
                    password: env::var("VOICE_PASSWORD").context("falta VOICE_PASSWORD")?,
                    secret: env::var("VOICE_SECRET")
                        .ok()
                        .filter(|secret| secret.len() >= 16)
                        .context("VOICE_SECRET debe tener al menos 16 caracteres")?,
                }),
                Err(_) => None,
            },
            sentry: dsn("SENTRY_DSN")?,
            sentry_web: dsn("SENTRY_WEB_DSN")?,
            mail: match (env::var("MAIL_URL"), env::var("MAIL_FROM")) {
                (Ok(url), Ok(from)) if !url.is_empty() && !from.is_empty() => {
                    if !mail::encrypted(&url) {
                        bail!("MAIL_URL debe ir cifrada: smtps://… o smtp://…?tls=required");
                    }
                    // La misma clave que guarda los faxes los abre para adjuntarlos.
                    let key = env::var("AUDIO_KEY")
                        .ok()
                        .and_then(|key| AudioKey::parse(&key).ok());
                    Some(mail::Sender::new(&url, &from, key)?)
                }
                _ => None,
            },
            fax: match (
                env::var("FAXAGE_USERNAME"),
                env::var("FAXAGE_COMPANY"),
                env::var("FAXAGE_PASSWORD"),
            ) {
                (Ok(username), Ok(company), Ok(password))
                    if !username.is_empty() && !company.is_empty() && !password.is_empty() =>
                {
                    Some(Faxage::new(username, company, password, None))
                }
                _ => None,
            },
            sms: match (env::var("SMS_REGION"), env::var("SMS_QUEUE_URL")) {
                (Ok(region), Ok(queue)) if !region.is_empty() && !queue.is_empty() => {
                    let configuration = env::var("SMS_CONFIGURATION_SET")
                        .ok()
                        .filter(|name| !name.is_empty());
                    // Las claves son las del rol del servidor: no se escriben en ningún sitio.
                    Some(AwsSms::new(region, queue, configuration, None))
                }
                _ => None,
            },
            app_url: match env::var("APP_URL") {
                Ok(url) if !url.is_empty() => {
                    if !url.starts_with("https://") && !url.starts_with("http://") {
                        bail!("APP_URL debe empezar por https://");
                    }
                    Some(url.trim_end_matches('/').to_owned())
                }
                _ => None,
            },
        })
    }
}
