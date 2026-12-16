use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};

use crate::voice::Voice;

pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    pub demo_mode: bool,
    pub web_dir: PathBuf,
    pub voice: Option<Voice>,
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
                    dir: dir.into(),
                    ws_url: env::var("VOICE_WS_URL").context("falta VOICE_WS_URL")?,
                    turn_url: env::var("VOICE_TURN_URL").context("falta VOICE_TURN_URL")?,
                    password: env::var("VOICE_PASSWORD").context("falta VOICE_PASSWORD")?,
                }),
                Err(_) => None,
            },
        })
    }
}
