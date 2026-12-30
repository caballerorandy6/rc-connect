//! FAXAGE: el proveedor por el que salen y entran los faxes de verdad.
//! Habla un único formulario por HTTPS y contesta en texto: una línea con el resultado o un «ERRnn: …».
//! Nada de lo que contesta se escribe en el registro: un error puede traer de vuelta lo enviado, claves incluidas.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::carriers::Delivery;

const URL: &str = "https://api.faxage.com/httpsfax.php";
/// Un fax recibido puede pesar más que lo que la biblioteca lee sin avisar.
const MAX_DOCUMENT: u64 = 30 * 1024 * 1024;

pub struct Faxage {
    url: String,
    username: String,
    company: String,
    password: String,
    agent: ureq::Agent,
}

impl std::fmt::Debug for Faxage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Sin las credenciales.
        f.debug_struct("Faxage")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// Un fax que espera en el proveedor a que lo recojamos.
#[derive(Debug, PartialEq, Eq)]
pub struct Arrival {
    /// Cómo lo llama el proveedor. No se repite.
    pub id: String,
    /// Quién lo envió, tal como lo dice la red. Puede no ser un número.
    pub from: String,
    /// El número de la clínica al que llegó, con su prefijo.
    pub to: String,
}

/// El código del error, sin el resto: lo demás puede repetir lo que se envió.
fn error_code(text: &str) -> Option<&str> {
    let code = text.trim_start().get(..5)?;
    (code.starts_with("ERR") && code[3..].bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

/// Diez cifras, que es como el proveedor escribe los números.
fn ten_digits(number: &str) -> Option<&str> {
    let digits = number.strip_prefix("+1").unwrap_or(number);
    (digits.len() == 10 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// El trabajo que el proveedor abrió para un envío.
fn job_id(answer: &str) -> Result<String> {
    if let Some(code) = error_code(answer) {
        bail!("el proveedor de fax rechazó el envío: {code}");
    }
    answer
        .trim()
        .strip_prefix("JOBID:")
        .map(str::trim)
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("el proveedor de fax contestó algo que no se entiende"))
}

/// Cómo acabó un envío, o nada si sigue en curso.
fn status_of(answer: &str, job: &str) -> Result<Option<Delivery>> {
    if let Some(code) = error_code(answer) {
        bail!("el proveedor de fax no dio el estado: {code}");
    }
    let record = answer
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .find(|fields| fields.first().map(|id| id.trim()) == Some(job))
        .ok_or_else(|| anyhow!("el proveedor de fax no conoce ese envío"))?;
    match record.get(4).map(|status| status.trim()) {
        Some("success") => Ok(Some(Delivery::Sent)),
        Some("failure") => Ok(Some(Delivery::Failed)),
        Some("pending") => Ok(None),
        _ => bail!("el proveedor de fax dio un estado que no se entiende"),
    }
}

/// Los faxes que esperan. Los que llegaron a un número que no se entiende se dejan fuera.
fn arrivals(answer: &str) -> Result<Vec<Arrival>> {
    match error_code(answer) {
        // No hay ninguno.
        Some("ERR11") => return Ok(Vec::new()),
        Some(code) => bail!("el proveedor de fax no dio la lista: {code}"),
        None => {}
    }
    Ok(answer
        .lines()
        .filter_map(|line| {
            // Identificador, fecha, quién llama y a qué número.
            let fields: Vec<_> = line.split('\t').map(str::trim).collect();
            let [id, _date, from, to, ..] = fields[..] else {
                return None;
            };
            let to = ten_digits(to)?;
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| Arrival {
                id: id.to_owned(),
                from: ten_digits(from)
                    .map_or_else(|| from.to_owned(), |digits| format!("+1{digits}")),
                to: format!("+1{to}"),
            })
        })
        .collect())
}

impl Faxage {
    /// `url` solo cambia en las pruebas.
    pub fn new(username: String, company: String, password: String, url: Option<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            // Un 500 también trae su texto: se lee igual.
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            url: url.unwrap_or_else(|| URL.into()),
            username,
            company,
            password,
            agent,
        }
    }

    /// Una petición. Espera a la red, así que va en un hilo aparte.
    async fn ask(
        self: &Arc<Self>,
        operation: &'static str,
        more: Vec<(&'static str, String)>,
    ) -> Result<Vec<u8>> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut form = vec![
                ("username", this.username.clone()),
                ("company", this.company.clone()),
                ("password", this.password.clone()),
                ("operation", operation.to_owned()),
            ];
            form.extend(more);
            let mut response = this
                .agent
                .post(&this.url)
                .send_form(form)
                // El error de la biblioteca no lleva lo enviado.
                .map_err(|error| anyhow!("no se pudo hablar con el proveedor de fax: {error}"))?;
            if !response.status().is_success() {
                bail!(
                    "el proveedor de fax contestó {}",
                    response.status().as_u16()
                );
            }
            response
                .body_mut()
                .with_config()
                .limit(MAX_DOCUMENT)
                .read_to_vec()
                .context("la respuesta del proveedor de fax llegó cortada")
        })
        .await?
    }

    async fn ask_text(
        self: &Arc<Self>,
        operation: &'static str,
        more: Vec<(&'static str, String)>,
    ) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.ask(operation, more).await?).into_owned())
    }

    /// Entrega un PDF para que salga como llamada del número de la clínica. Devuelve el trabajo abierto.
    pub async fn send(self: &Arc<Self>, from: &str, to: &str, pdf: &[u8]) -> Result<String> {
        let to = ten_digits(to).context("el destino no es un número de diez cifras")?;
        let mut form = vec![
            ("recipname", "Fax".to_owned()),
            ("faxno", to.to_owned()),
            ("faxfilenames[]", "fax.pdf".to_owned()),
            ("faxfiledata[]", STANDARD.encode(pdf)),
        ];
        if let Some(from) = ten_digits(from) {
            form.push(("callerid", from.to_owned()));
        }
        job_id(&self.ask_text("sendfax", form).await?)
    }

    /// Cómo acabó un envío, o nada si sigue en curso.
    pub async fn status(self: &Arc<Self>, job: &str) -> Result<Option<Delivery>> {
        let answer = self
            .ask_text("status", vec![("jobid", job.to_owned())])
            .await?;
        status_of(&answer, job)
    }

    /// Los faxes recibidos que aún no hemos recogido, del más antiguo al más nuevo.
    pub async fn waiting(self: &Arc<Self>) -> Result<Vec<Arrival>> {
        let form = vec![("unhandled", "1".to_owned()), ("idasc", "1".to_owned())];
        arrivals(&self.ask_text("listfax", form).await?)
    }

    /// El documento de un fax recibido, en PDF.
    pub async fn document(self: &Arc<Self>, id: &str) -> Result<Vec<u8>> {
        let form = vec![("faxid", id.to_owned()), ("informat", "pdf".to_owned())];
        let document = self.ask("getfax", form).await?;
        if let Some(code) = std::str::from_utf8(&document[..document.len().min(5)])
            .ok()
            .and_then(error_code)
        {
            bail!("el proveedor de fax no dio el documento: {code}");
        }
        Ok(document)
    }

    /// Marca un fax como recogido, para que no vuelva a salir en la lista.
    pub async fn collected(self: &Arc<Self>, id: &str) -> Result<()> {
        let form = vec![("recvid", id.to_owned()), ("handled", "1".to_owned())];
        let answer = self.ask_text("handled", form).await?;
        match error_code(&answer) {
            // Ya estaba marcado.
            None | Some("ERR39") => Ok(()),
            Some(code) => bail!("el proveedor de fax no marcó el fax: {code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entiende_el_trabajo_que_abre_un_envio() {
        assert_eq!(job_id("JOBID: 123456\n").unwrap(), "123456");
        assert_eq!(job_id("JOBID:7").unwrap(), "7");
        for answer in ["", "JOBID: ", "JOBID: abc", "OK", "<html>"] {
            assert!(job_id(answer).is_err(), "{answer}");
        }
    }

    #[test]
    fn de_un_error_solo_cuenta_el_codigo() {
        // El proveedor devuelve lo enviado cuando no entiende la petición.
        let error =
            job_id("ERR08: Unknown operation specified or bad POST password=secreta").unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains("ERR08"), "{text}");
        assert!(!text.contains("secreta"), "{text}");
        assert_eq!(error_code("ERR02: Login incorrect"), Some("ERR02"));
        assert_eq!(error_code("ERROR"), None);
        assert_eq!(error_code("JOBID: 1"), None);
        assert_eq!(error_code("ERR"), None);
    }

    #[test]
    fn lee_como_acabo_un_envio() {
        let record = |job: &str, status: &str| {
            format!(
                "{job}\t99\tFax\t7135550142\t{status}\tAlgo legible\t2026-12-24 10:00:00\t2026-12-24 10:01:00\t00:00:40"
            )
        };
        assert_eq!(
            status_of(&record("12", "success"), "12").unwrap(),
            Some(Delivery::Sent)
        );
        assert_eq!(
            status_of(&record("12", "failure"), "12").unwrap(),
            Some(Delivery::Failed)
        );
        assert_eq!(status_of(&record("12", "pending"), "12").unwrap(), None);
        // Entre varios, el que se pidió.
        let both = format!("{}\n{}", record("11", "failure"), record("12", "success"));
        assert_eq!(status_of(&both, "12").unwrap(), Some(Delivery::Sent));
        assert!(status_of(&record("11", "success"), "12").is_err());
        assert!(status_of(&record("12", "raro"), "12").is_err());
        assert!(
            status_of(
                "ERR06: No jobs to display or job id specified not found",
                "12"
            )
            .is_err()
        );
    }

    #[test]
    fn lee_la_lista_de_faxes_que_esperan() {
        assert_eq!(
            arrivals("ERR11: No incoming faxes available").unwrap(),
            vec![]
        );
        assert!(arrivals("ERR02: Login incorrect").is_err());
        let list = "501\t2026-12-24 09:00:00\t7135550142\t7135550170\n\
                    502\t2026-12-24 09:05:00\tUnknown\t7135550170\n\
                    503\t2026-12-24 09:06:00\t7135550142\tno-es-un-numero\n\
                    cortada\n";
        assert_eq!(
            arrivals(list).unwrap(),
            vec![
                Arrival {
                    id: "501".into(),
                    from: "+17135550142".into(),
                    to: "+17135550170".into()
                },
                Arrival {
                    id: "502".into(),
                    from: "Unknown".into(),
                    to: "+17135550170".into()
                },
            ]
        );
    }

    #[test]
    fn escribe_los_numeros_como_los_quiere_el_proveedor() {
        assert_eq!(ten_digits("+17135550142"), Some("7135550142"));
        assert_eq!(ten_digits("7135550142"), Some("7135550142"));
        for number in [
            "",
            "+447135550142",
            "713555014",
            "713555014a",
            "17135550142",
        ] {
            assert_eq!(ten_digits(number), None, "{number}");
        }
    }

    /// Habla con el proveedor de verdad, con una cuenta que no existe: comprueba el cifrado y el formato.
    /// Sale a internet, así que solo corre si se pide: `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore = "sale a internet"]
    async fn el_proveedor_de_verdad_rechaza_una_cuenta_que_no_existe() {
        let faxage = Arc::new(Faxage::new(
            "no-existe".into(),
            "0".into(),
            "no-existe".into(),
            None,
        ));
        let error = faxage.status("1").await.unwrap_err();
        assert!(format!("{error:#}").contains("ERR02"), "{error:#}");
    }
}
