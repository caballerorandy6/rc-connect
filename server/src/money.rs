//! Cálculos de dinero en centavos enteros. Lo que no se sabe es `None`, nunca cero.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Ahorro mínimo por clínica, en centésimas de punto. Es una hipótesis del encargo.
pub const MINIMUM_SAVINGS_BP: i64 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Totals {
    pub spend_cents: Option<i64>,
    /// Falso si a alguna sede con contactos de la campaña le falta el gasto.
    pub spend_is_complete: bool,
    pub paid_cents: i64,
    pub refunded_cents: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClinicCost {
    pub current_cents: Option<i64>,
    pub proposed_cents: Option<i64>,
}

/// De mejor a peor: la oferta vale lo que su peor clínica.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Saves,
    BelowMinimum,
    /// Falta lo que paga hoy alguna clínica, o lo que pagaría.
    Pending,
    PaysMore,
}

impl Totals {
    pub fn net_cents(&self) -> i64 {
        self.paid_cents - self.refunded_cents
    }

    /// Cobrado neto por cada dólar gastado, en centésimas: 360 es 3,6×.
    pub fn return_hundredths(&self) -> Option<i64> {
        let spend = self
            .spend_cents
            .filter(|spend| self.spend_is_complete && *spend > 0)?;
        Some(self.net_cents() * 100 / spend)
    }
}

/// Importe con punto decimal y dos decimales como mucho. Nada de redondeos ni suposiciones.
pub fn parse_cents(text: &str) -> Option<i64> {
    let (whole, decimals) = match text.trim().split_once('.') {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (text.trim(), None),
    };
    let digits = |part: &str, longest| {
        (1..=longest).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    if !digits(whole, 10) || !decimals.is_none_or(|part| digits(part, 2)) {
        return None;
    }
    let cents: i64 = format!("{:0<2}", decimals.unwrap_or("")).parse().ok()?;
    let total = whole.parse::<i64>().ok()? * 100 + cents;
    (total < 1_000_000_000_000).then_some(total)
}

impl ClinicCost {
    /// Lo de hoy y lo propuesto, si se saben los dos. Pagar cero hoy también hay que revisarlo.
    fn known(&self) -> Option<(i64, i64)> {
        Some((
            self.current_cents.filter(|cents| *cents > 0)?,
            self.proposed_cents?,
        ))
    }

    /// Ahorro en centésimas de punto: 1.500 es el 15 %.
    pub fn savings_bp(&self) -> Option<i64> {
        let (current, proposed) = self.known()?;
        Some((current - proposed) * 10_000 / current)
    }

    pub fn verdict(&self) -> Verdict {
        match self.known() {
            None => Verdict::Pending,
            Some((current, proposed)) if proposed > current => Verdict::PaysMore,
            // Con enteros: un redondeo no puede aprobar una oferta.
            Some((current, proposed))
                if proposed * 10_000 > current * (10_000 - MINIMUM_SAVINGS_BP) =>
            {
                Verdict::BelowMinimum
            }
            Some(_) => Verdict::Saves,
        }
    }
}

/// El ahorro de la red es informativo: no compensa que una clínica pague más.
pub fn network_savings_bp(clinics: &[ClinicCost]) -> Option<i64> {
    let (mut current, mut proposed) = (0, 0);
    for clinic in clinics {
        let known = clinic.known()?;
        current += known.0;
        proposed += known.1;
    }
    ClinicCost {
        current_cents: Some(current),
        proposed_cents: Some(proposed),
    }
    .savings_bp()
}

pub fn verdict(clinics: &[ClinicCost]) -> Verdict {
    clinics
        .iter()
        .map(ClinicCost::verdict)
        .max()
        .unwrap_or(Verdict::Pending)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(spend_cents: Option<i64>, complete: bool) -> Totals {
        Totals {
            spend_cents,
            spend_is_complete: complete,
            paid_cents: 60_000,
            refunded_cents: 6_000,
        }
    }

    #[test]
    fn el_ejemplo_del_encargo_da_540_netos_y_3_6_veces() {
        let example = totals(Some(15_000), true);
        assert_eq!(example.net_cents(), 54_000);
        assert_eq!(example.return_hundredths(), Some(360));
    }

    #[test]
    fn sin_gasto_completo_no_hay_retorno() {
        for (spend, complete) in [(None, false), (Some(15_000), false), (Some(0), true)] {
            let unknown = totals(spend, complete);
            assert_eq!(unknown.net_cents(), 54_000);
            assert_eq!(unknown.return_hundredths(), None, "{spend:?} {complete}");
        }
    }

    #[test]
    fn devolver_mas_de_lo_cobrado_da_retorno_negativo() {
        let losing = Totals {
            paid_cents: 0,
            ..totals(Some(10_000), true)
        };
        assert_eq!(losing.net_cents(), -6_000);
        assert_eq!(losing.return_hundredths(), Some(-60));
    }

    #[test]
    fn lee_importes_exactos_y_rechaza_los_dudosos() {
        for (text, cents) in [
            ("150", 15_000),
            ("150.5", 15_050),
            (" 0.07 ", 7),
            ("0", 0),
            ("1234567.89", 123_456_789),
        ] {
            assert_eq!(parse_cents(text), Some(cents), "{text}");
        }
        for text in [
            "",
            ".",
            "1.",
            ".5",
            "-5",
            "+5",
            "1,50",
            "1.234",
            "1e3",
            "12 3",
            "10000000000",
            "١٢",
        ] {
            assert_eq!(parse_cents(text), None, "{text}");
        }
    }

    fn clinic(current: Option<i64>, proposed: i64) -> ClinicCost {
        ClinicCost {
            current_cents: current,
            proposed_cents: Some(proposed),
        }
    }

    #[test]
    fn la_oferta_falla_si_una_clinica_paga_mas_aunque_la_red_ahorre() {
        let offer = [clinic(Some(10_000), 10_500), clinic(Some(20_000), 15_000)];
        assert_eq!(network_savings_bp(&offer), Some(1_500));
        assert_eq!(offer[0].savings_bp(), Some(-500));
        assert_eq!(verdict(&offer), Verdict::PaysMore);
    }

    #[test]
    fn un_coste_desconocido_deja_la_oferta_pendiente() {
        for unknown in [None, Some(0)] {
            let offer = [clinic(unknown, 10_000), clinic(Some(20_000), 15_000)];
            assert_eq!(offer[0].savings_bp(), None);
            assert_eq!(network_savings_bp(&offer), None);
            assert_eq!(verdict(&offer), Verdict::Pending);
        }
        // Que falte un dato no tapa que otra clínica ya paga más.
        let offer = [clinic(None, 10_000), clinic(Some(10_000), 10_001)];
        assert_eq!(verdict(&offer), Verdict::PaysMore);
        let unpriced = ClinicCost {
            current_cents: Some(10_000),
            proposed_cents: None,
        };
        assert_eq!(verdict(&[unpriced]), Verdict::Pending);
        assert_eq!(verdict(&[]), Verdict::Pending);
    }

    #[test]
    fn cada_clinica_debe_ahorrar_al_menos_un_diez_por_ciento() {
        for (proposed, expected) in [
            (9_000, Verdict::Saves),
            (9_001, Verdict::BelowMinimum),
            (10_000, Verdict::BelowMinimum),
            (10_001, Verdict::PaysMore),
        ] {
            assert_eq!(
                verdict(&[clinic(Some(10_000), proposed)]),
                expected,
                "{proposed}"
            );
        }
    }
}
