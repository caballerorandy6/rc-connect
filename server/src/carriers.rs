//! Quien lleva por la red lo que sale de la aplicación: faxes, mensajes de texto y avisos a Google Ads.
//! Cambiar de proveedor es añadir otra variante aquí; el resto de la aplicación solo conoce `send` y `report`.
//! Los de la demo no envían nada.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::{awssms::AwsSms, faxage::Faxage};

/// En la demo, este fax comunica siempre: sirve para ver un envío fallido.
pub const DEMO_BUSY_FAX: &str = "+17135550199";
/// En la demo, este teléfono es un fijo: no recibe mensajes de texto.
pub const DEMO_LANDLINE: &str = "+17135550101";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    Failed,
}

/// Lo que se sabe de un fax nada más entregarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaxOutcome {
    Done(Delivery),
    /// El proveedor lo ha aceptado y dirá más tarde cómo acabó. Lleva su referencia.
    Queued(String),
}

#[derive(Clone, Debug)]
pub enum FaxCarrier {
    /// Da por entregado todo salvo lo que va al número que comunica.
    Demo,
    Faxage(Arc<Faxage>),
}

impl FaxCarrier {
    /// `from` es el número de fax de la clínica: es el que ve quien lo recibe.
    pub async fn send(&self, from: &str, to: &str, pdf: &[u8]) -> anyhow::Result<FaxOutcome> {
        match self {
            Self::Demo if to == DEMO_BUSY_FAX => Ok(FaxOutcome::Done(Delivery::Failed)),
            Self::Demo => Ok(FaxOutcome::Done(Delivery::Sent)),
            Self::Faxage(faxage) => faxage.send(from, to, pdf).await.map(FaxOutcome::Queued),
        }
    }
}

/// Lo que se sabe de un mensaje nada más entregarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmsOutcome {
    Done(Delivery),
    /// El proveedor lo ha aceptado y dirá más tarde si llegó. Lleva su referencia.
    Queued(String),
}

#[derive(Clone, Debug)]
pub enum SmsCarrier {
    /// Da por entregado todo salvo lo que va al fijo.
    Demo,
    Aws(Arc<AwsSms>),
}

impl SmsCarrier {
    pub async fn send(&self, from: &str, to: &str, text: &str) -> anyhow::Result<SmsOutcome> {
        match self {
            Self::Demo if to == DEMO_LANDLINE => Ok(SmsOutcome::Done(Delivery::Failed)),
            Self::Demo => Ok(SmsOutcome::Done(Delivery::Sent)),
            Self::Aws(aws) => aws.send(from, to, text).await.map(SmsOutcome::Queued),
        }
    }
}

/// Una llamada que vino de un anuncio.
#[derive(Debug)]
pub struct AdCall<'a> {
    /// El clic del anuncio, si el visitante pasó por la web.
    pub gclid: Option<&'a str>,
    pub caller: Option<&'a str>,
    pub at: DateTime<Utc>,
}

pub const DEMO_BAD_CLICK: &str = "clic-caducado";

#[derive(Clone, Copy, Debug)]
pub enum AdsCarrier {
    /// Da por recibido todo salvo el clic caducado.
    Demo,
}

impl AdsCarrier {
    #[allow(
        clippy::unused_async,
        reason = "un proveedor de verdad espera a la red"
    )]
    pub async fn report(self, call: &AdCall<'_>) -> anyhow::Result<Delivery> {
        match self {
            Self::Demo if call.gclid == Some(DEMO_BAD_CLICK) => Ok(Delivery::Failed),
            Self::Demo => Ok(Delivery::Sent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn los_de_la_demo_entregan_todo_menos_a_sus_numeros_de_fallo() {
        let fax = FaxCarrier::Demo;
        assert_eq!(
            fax.send("", "+17135550142", b"").await.unwrap(),
            FaxOutcome::Done(Delivery::Sent)
        );
        assert_eq!(
            fax.send("", DEMO_BUSY_FAX, b"").await.unwrap(),
            FaxOutcome::Done(Delivery::Failed)
        );
        let sms = SmsCarrier::Demo;
        assert_eq!(
            sms.send("+12815550101", "+17135550100", "Hola")
                .await
                .unwrap(),
            SmsOutcome::Done(Delivery::Sent)
        );
        assert_eq!(
            sms.send("+12815550101", DEMO_LANDLINE, "Hola")
                .await
                .unwrap(),
            SmsOutcome::Done(Delivery::Failed)
        );
        let ads = AdsCarrier::Demo;
        let call = |gclid| AdCall {
            gclid,
            caller: None,
            at: DateTime::UNIX_EPOCH,
        };
        assert_eq!(ads.report(&call(None)).await.unwrap(), Delivery::Sent);
        assert_eq!(
            ads.report(&call(Some(DEMO_BAD_CLICK))).await.unwrap(),
            Delivery::Failed
        );
    }
}
