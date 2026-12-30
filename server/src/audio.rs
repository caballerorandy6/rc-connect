//! Custodia de los audios: se cifran al acabar la llamada y se borran los que ya no hacen falta.
//!
//! La centralita deja cada audio en `mensajes/` o `grabaciones/` con el nombre de la llamada.

use std::{
    collections::HashMap,
    fmt,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use sqlx::PgPool;
use tokio::fs;

use crate::monitoring;

pub const VOICEMAILS: &str = "mensajes";
pub const RECORDINGS: &str = "grabaciones";
/// Lo que se da a la centralita para terminar de escribir.
const SETTLE: Duration = Duration::from_secs(5);
/// Un audio sin llamada se conserva un día, por si el fallo está en otra parte.
const ORPHAN: Duration = Duration::from_secs(24 * 60 * 60);

/// Clave con la que se guardan los audios. Si se pierde, no se pueden recuperar.
#[derive(Clone)]
pub struct AudioKey(Arc<RandomizedNonceKey>);

impl fmt::Debug for AudioKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AudioKey(..)")
    }
}

impl AudioKey {
    /// 32 bytes escritos en hexadecimal.
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("la clave de los audios debe tener 64 cifras hexadecimales");
        }
        let bytes = (0..text.len())
            .step_by(2)
            .map(|start| u8::from_str_radix(&text[start..start + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        let key = RandomizedNonceKey::new(&AES_256_GCM, &bytes)
            .map_err(|_| anyhow!("la clave de los audios no es válida"))?;
        Ok(Self(Arc::new(key)))
    }

    /// La de la demo sin centralita. Es pública: solo vale para datos inventados.
    pub fn demo() -> Self {
        Self::parse(&"0".repeat(64)).expect("la clave de la demo es válida")
    }

    /// El nombre va firmado: un audio no se puede hacer pasar por el de otra llamada.
    pub fn seal(&self, name: &str, mut audio: Vec<u8>) -> Result<Vec<u8>> {
        let nonce = self
            .0
            .seal_in_place_append_tag(Aad::from(name.as_bytes()), &mut audio)
            .map_err(|_| anyhow!("no se pudo cifrar un audio"))?;
        let mut sealed = nonce.as_ref().to_vec();
        sealed.append(&mut audio);
        Ok(sealed)
    }

    pub fn open(&self, name: &str, sealed: &[u8]) -> Result<Vec<u8>> {
        let (nonce, audio) = sealed
            .split_at_checked(NONCE_LEN)
            .context("el audio cifrado está incompleto")?;
        let nonce = Nonce::try_assume_unique_for_key(nonce)
            .map_err(|_| anyhow!("el audio cifrado está incompleto"))?;
        let mut audio = audio.to_vec();
        let length = self
            .0
            .open_in_place(nonce, Aad::from(name.as_bytes()), &mut audio)
            .map_err(|_| anyhow!("el audio no se puede descifrar"))?
            .len();
        audio.truncate(length);
        Ok(audio)
    }
}

/// Dónde están los audios, con qué clave se guardan y cuántos días.
#[derive(Clone, Debug)]
pub struct Store {
    pub dir: PathBuf,
    pub key: AudioKey,
    pub days: i32,
}

async fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path).await {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[derive(sqlx::FromRow)]
struct Kept {
    voice_id: String,
    has_ended: bool,
    has_voicemail: bool,
    has_recording: bool,
}

impl Store {
    fn path(&self, folder: &str, call: &str, extension: &str) -> PathBuf {
        self.dir.join(format!("{folder}/{call}.{extension}"))
    }

    /// Primero el original: solo se borra cuando el cifrado ya está en su sitio.
    pub async fn load(&self, folder: &str, call: &str) -> Result<Vec<u8>> {
        if let Some(audio) = read(&self.path(folder, call, "wav")).await? {
            return Ok(audio);
        }
        let sealed = read(&self.path(folder, call, "cifrado"))
            .await?
            .context("falta el archivo de audio")?;
        self.key.open(&format!("{folder}/{call}"), &sealed)
    }

    async fn encrypt(&self, folder: &str, call: &str) -> Result<()> {
        let original = self.path(folder, call, "wav");
        let Some(audio) = read(&original).await? else {
            return Ok(());
        };
        let sealed = self.key.seal(&format!("{folder}/{call}"), audio)?;
        let draft = self.path(folder, call, "nuevo");
        fs::write(&draft, sealed).await?;
        fs::rename(&draft, self.path(folder, call, "cifrado")).await?;
        remove(&original).await
    }

    /// Cifra lo terminado y borra lo caducado, lo vacío y lo que ya no es de ninguna llamada.
    /// Hay que llamarla con todo lo de la centralita leído: si no, una llamada nueva parecería no existir.
    pub async fn tidy(&self, pool: &PgPool) -> Result<()> {
        // La hora de verdad, no la del reloj de la demo.
        sqlx::query(
            "UPDATE voice_calls v SET has_voicemail = false, has_recording = false
             FROM calls k
             WHERE k.id = v.call_id AND (v.has_voicemail OR v.has_recording)
               AND k.ended_at - v.shift < now() - make_interval(days => $1)",
        )
        .bind(self.days)
        .execute(pool)
        .await?;
        for folder in [VOICEMAILS, RECORDINGS] {
            self.tidy_folder(pool, folder).await?;
        }
        Ok(())
    }

    async fn tidy_folder(&self, pool: &PgPool, folder: &str) -> Result<()> {
        let mut files = Vec::new();
        let mut entries = fs::read_dir(self.dir.join(folder)).await?;
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name();
            let Some((call, extension)) = name.to_str().and_then(|name| name.rsplit_once('.'))
            else {
                continue;
            };
            // Pudo desaparecer entre medias.
            let Ok(metadata) = entry.metadata().await else {
                continue;
            };
            let age = metadata.modified()?.elapsed().unwrap_or_default();
            if matches!(extension, "wav" | "cifrado" | "nuevo") && age >= SETTLE {
                files.push((call.to_owned(), extension.to_owned(), age));
            }
        }
        let names: Vec<&str> = files.iter().map(|(call, ..)| call.as_str()).collect();
        let calls: HashMap<String, Kept> = sqlx::query_as(
            "SELECT v.voice_id, k.ended_at IS NOT NULL AS has_ended, v.has_voicemail, v.has_recording
             FROM voice_calls v JOIN calls k ON k.id = v.call_id WHERE v.voice_id = ANY($1)",
        )
        .bind(names)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|call: Kept| (call.voice_id.clone(), call))
        .collect();
        for (call, extension, age) in &files {
            let is_wanted = match calls.get(call) {
                None => *age < ORPHAN,
                Some(kept) if !kept.has_ended => true,
                Some(kept) if folder == VOICEMAILS => kept.has_voicemail,
                Some(kept) => kept.has_recording,
            };
            let is_finished = calls.get(call).is_some_and(|kept| kept.has_ended);
            let done = if !is_wanted {
                remove(&self.path(folder, call, extension)).await
            } else if is_finished && extension == "wav" {
                self.encrypt(folder, call).await
            } else {
                Ok(())
            };
            // Un archivo con problemas no impide cuidar de los demás.
            if let Err(error) = done {
                tracing::error!(?error, "no se pudo guardar o borrar un audio");
                monitoring::report("audios", &monitoring::name_of(&error));
            }
        }
        Ok(())
    }

    /// Al reiniciar la demo no queda ningún audio.
    pub async fn clear(&self) -> Result<()> {
        for folder in [VOICEMAILS, RECORDINGS] {
            let mut entries = fs::read_dir(self.dir.join(folder)).await?;
            while let Some(entry) = entries.next_entry().await? {
                remove(&entry.path()).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(digit: &str) -> AudioKey {
        AudioKey::parse(&digit.repeat(64)).unwrap()
    }

    #[test]
    fn lo_cifrado_no_se_reconoce_y_vuelve_igual() {
        let audio = b"una voz inventada".to_vec();
        let one = key("a").seal("mensajes/1.1", audio.clone()).unwrap();
        let two = key("a").seal("mensajes/1.1", audio.clone()).unwrap();
        assert!(!one.windows(5).any(|part| part == b"voz i"));
        assert_ne!(one, two, "dos veces lo mismo no se guarda igual");
        assert_eq!(key("a").open("mensajes/1.1", &one).unwrap(), audio);
    }

    #[test]
    fn no_se_abre_con_otra_clave_ni_en_otra_llamada_ni_si_lo_cambian() {
        let sealed = key("a").seal("mensajes/1.1", b"voz".to_vec()).unwrap();
        assert!(key("b").open("mensajes/1.1", &sealed).is_err());
        assert!(key("a").open("mensajes/1.2", &sealed).is_err());
        assert!(key("a").open("grabaciones/1.1", &sealed).is_err());
        let mut changed = sealed.clone();
        changed[NONCE_LEN] ^= 1;
        assert!(key("a").open("mensajes/1.1", &changed).is_err());
        assert!(key("a").open("mensajes/1.1", &sealed[..5]).is_err());
    }

    #[test]
    fn la_clave_tiene_que_ser_completa_y_no_se_muestra() {
        for text in ["", "abc", &"z".repeat(64), &"a".repeat(63), &"ñ".repeat(32)] {
            assert!(AudioKey::parse(text).is_err(), "{text}");
        }
        assert_eq!(format!("{:?}", key("a")), "AudioKey(..)");
    }
}
