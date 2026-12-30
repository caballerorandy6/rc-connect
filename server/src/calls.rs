//! Qué pasó en una llamada, deducido de sus eventos.
//!
//! El resultado se calcula siempre con todos los eventos guardados, así que no importa
//! en qué orden lleguen ni si alguno se repite.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Outcome {
    InProgress,
    /// Hubo conversación con una persona.
    Answered,
    /// Algo descolgó, pero no consta que hablara una persona.
    Unconfirmed,
    Voicemail,
    Missed,
    Busy,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// Una persona que contesta pulsando un botón en la aplicación.
    Agent,
    /// Una centralita u otro número: puede descolgar una máquina.
    PhoneSystem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unreached {
    Busy,
    NoAnswer,
    Failed,
}

/// Lo que elige quien llama en el menú.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Topic {
    Appointments,
    Billing,
}

/// Cada destino que se intenta es un tramo de la misma llamada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventKind {
    Started,
    /// La clínica estaba cerrada: no suena en ningún puesto.
    Closed,
    /// Pasa a sonar en otra clínica de la red.
    Forwarded,
    MenuChosen {
        topic: Topic,
    },
    Ringing {
        leg: u8,
        target: Target,
    },
    Answered {
        leg: u8,
    },
    HumanConfirmed {
        leg: u8,
    },
    NotReached {
        leg: u8,
        reason: Unreached,
    },
    VoicemailLeft,
    /// Hay audio de la conversación.
    Recorded,
    Ended,
    Corrected {
        outcome: Outcome,
        reason: String,
        by: Uuid,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Event {
    /// Identifica el evento en su origen: si se repite, es el mismo.
    pub key: String,
    /// Desempata los eventos de un mismo instante.
    pub sequence: i32,
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub outcome: Outcome,
    /// Lo que dicen los eventos, sin correcciones.
    pub original_outcome: Outcome,
    pub legs: i16,
    pub ended_at: Option<DateTime<Utc>>,
    pub after_hours: bool,
    pub topic: Option<Topic>,
}

#[derive(Default)]
struct Leg {
    target: Option<Target>,
    answered: bool,
    human: bool,
    unreached: Option<Unreached>,
}

pub fn summarize(events: &[Event]) -> Summary {
    let mut legs: BTreeMap<u8, Leg> = BTreeMap::new();
    let mut voicemail = false;
    let mut after_hours = false;
    let mut chosen = None;
    let mut ended_at = None;
    let mut correction: Option<(DateTime<Utc>, i32, Outcome)> = None;
    for event in events {
        match &event.kind {
            EventKind::Started | EventKind::Recorded | EventKind::Forwarded => {}
            EventKind::Closed => after_hours = true,
            EventKind::MenuChosen { topic } => chosen = Some(*topic),
            EventKind::Ringing { leg, target } => {
                legs.entry(*leg).or_default().target = Some(*target);
            }
            EventKind::Answered { leg } => legs.entry(*leg).or_default().answered = true,
            EventKind::HumanConfirmed { leg } => legs.entry(*leg).or_default().human = true,
            EventKind::NotReached { leg, reason } => {
                legs.entry(*leg).or_default().unreached = Some(*reason);
            }
            EventKind::VoicemailLeft => voicemail = true,
            EventKind::Ended => ended_at = Some(event.at),
            EventKind::Corrected { outcome, .. } => {
                // Vale la última corrección, llegue cuando llegue.
                if correction
                    .is_none_or(|(at, sequence, _)| (at, sequence) < (event.at, event.sequence))
                {
                    correction = Some((event.at, event.sequence, *outcome));
                }
            }
        }
    }

    let all_unreached =
        |reason| !legs.is_empty() && legs.values().all(|leg| leg.unreached == Some(reason));
    let spoke = |leg: &Leg| leg.human || (leg.answered && leg.target == Some(Target::Agent));
    let last_unanswered = legs
        .values()
        .next_back()
        .is_some_and(|leg| !leg.answered && !leg.human);
    let original_outcome = if ended_at.is_none() {
        Outcome::InProgress
    } else if voicemail {
        // Aunque antes hablara con alguien: dejó un mensaje y espera respuesta.
        Outcome::Voicemail
    } else if legs.values().any(spoke) {
        // Si se cortó mientras se la pasaban a otra persona, sigue esperando respuesta.
        if last_unanswered {
            Outcome::Missed
        } else {
            Outcome::Answered
        }
    } else if legs.values().any(|leg| leg.answered) {
        Outcome::Unconfirmed
    } else if all_unreached(Unreached::Busy) {
        Outcome::Busy
    } else if all_unreached(Unreached::Failed) {
        Outcome::Failed
    } else {
        Outcome::Missed
    };
    Summary {
        outcome: correction.map_or(original_outcome, |(_, _, outcome)| outcome),
        original_outcome,
        legs: i16::try_from(legs.len()).expect("un tramo se numera con u8"),
        ended_at,
        after_hours,
        topic: chosen,
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::{EventKind::*, *};
    use crate::{clock, simulator::Scenario};

    fn events(kinds: impl IntoIterator<Item = EventKind>) -> Vec<Event> {
        (0..)
            .zip(kinds)
            .map(|(sequence, kind)| Event {
                key: sequence.to_string(),
                sequence,
                at: clock::start() + TimeDelta::seconds(i64::from(sequence)),
                kind,
            })
            .collect()
    }

    #[test]
    fn cada_escenario_tiene_su_resultado() {
        for (scenario, outcome, legs) in [
            (Scenario::Answered, Outcome::Answered, 1),
            (Scenario::Busy, Outcome::Busy, 1),
            (Scenario::NoAnswer, Outcome::Missed, 1),
            (Scenario::Forwarded, Outcome::Answered, 2),
            (Scenario::Voicemail, Outcome::Voicemail, 1),
            (Scenario::Failed, Outcome::Failed, 1),
            (Scenario::PhoneSystem, Outcome::Unconfirmed, 1),
        ] {
            let events = scenario.events(clock::start());
            let summary = summarize(&events);
            assert_eq!(
                (summary.outcome, summary.legs),
                (outcome, legs),
                "{scenario:?}"
            );
            assert_eq!(summary.original_outcome, outcome);
            assert_eq!(summary.ended_at, events.last().map(|event| event.at));
        }
    }

    #[test]
    fn el_orden_y_las_repeticiones_no_cambian_nada() {
        for scenario in Scenario::ALL {
            let ordered = scenario.events(clock::start());
            let expected = summarize(&ordered);
            for start in 0..ordered.len() {
                let mut shuffled = ordered.clone();
                shuffled.rotate_left(start);
                assert_eq!(summarize(&shuffled), expected, "{scenario:?}");
                shuffled.reverse();
                shuffled.extend(ordered.clone());
                assert_eq!(summarize(&shuffled), expected, "{scenario:?}");
            }
        }
    }

    #[test]
    fn no_hay_resultado_hasta_que_termina() {
        let ringing = [
            Started,
            Ringing {
                leg: 1,
                target: Target::Agent,
            },
        ];
        assert_eq!(summarize(&events(ringing)).outcome, Outcome::InProgress);
        assert_eq!(summarize(&[]).outcome, Outcome::InProgress);
    }

    #[test]
    fn si_se_corta_al_pasarla_hay_que_devolver_la_llamada() {
        let ringing = |leg| Ringing {
            leg,
            target: Target::Agent,
        };
        let talked = [Started, ringing(1), Answered { leg: 1 }, ringing(2)];
        let with = |more: &[EventKind]| summarize(&events([&talked[..], more].concat())).outcome;
        let unreached = NotReached {
            leg: 2,
            reason: Unreached::NoAnswer,
        };
        assert_eq!(with(&[Ended]), Outcome::Missed);
        assert_eq!(with(&[unreached, Ended]), Outcome::Missed);
        assert_eq!(with(&[Answered { leg: 2 }, Ended]), Outcome::Answered);
    }

    #[test]
    fn con_la_clinica_cerrada_hay_que_devolver_la_llamada() {
        let summary = summarize(&events([Started, Closed, Ended]));
        assert_eq!((summary.outcome, summary.legs), (Outcome::Missed, 0));
        assert!(summary.after_hours);
        let summary = summarize(&events([Started, Closed, VoicemailLeft, Ended]));
        assert_eq!(summary.outcome, Outcome::Voicemail);
    }

    #[test]
    fn recuerda_lo_que_eligio_en_el_menu() {
        let topic = Topic::Billing;
        let summary = summarize(&events([Started, MenuChosen { topic }, Ended]));
        assert_eq!(summary.topic, Some(topic));
        assert!(!summary.after_hours);
    }

    #[test]
    fn que_descuelgue_una_centralita_no_es_contacto_humano() {
        let mut kinds = vec![
            Started,
            Ringing {
                leg: 1,
                target: Target::PhoneSystem,
            },
            Answered { leg: 1 },
            Ended,
        ];
        assert_eq!(
            summarize(&events(kinds.clone())).outcome,
            Outcome::Unconfirmed
        );
        // La prueba puede llegar después de colgar.
        kinds.push(HumanConfirmed { leg: 1 });
        assert_eq!(summarize(&events(kinds)).outcome, Outcome::Answered);
        // Si no se sabe quién descolgó, tampoco se supone.
        let unknown = [Started, Answered { leg: 1 }, Ended];
        assert_eq!(summarize(&events(unknown)).outcome, Outcome::Unconfirmed);
    }

    #[test]
    fn un_mensaje_tras_una_transferencia_fallida_no_se_pierde() {
        let kinds = [
            Started,
            Ringing {
                leg: 1,
                target: Target::Agent,
            },
            Answered { leg: 1 },
            Ringing {
                leg: 2,
                target: Target::Agent,
            },
            NotReached {
                leg: 2,
                reason: Unreached::NoAnswer,
            },
            VoicemailLeft,
            Ended,
        ];
        assert_eq!(summarize(&events(kinds)).outcome, Outcome::Voicemail);
    }

    #[test]
    fn colgar_mientras_suena_es_una_llamada_perdida() {
        let kinds = [
            Started,
            Ringing {
                leg: 1,
                target: Target::Agent,
            },
            Ended,
        ];
        assert_eq!(summarize(&events(kinds)).outcome, Outcome::Missed);
    }

    #[test]
    fn si_los_tramos_fallan_por_motivos_distintos_es_perdida() {
        let kinds = [
            Started,
            NotReached {
                leg: 1,
                reason: Unreached::Busy,
            },
            NotReached {
                leg: 2,
                reason: Unreached::NoAnswer,
            },
            Ended,
        ];
        assert_eq!(summarize(&events(kinds)).outcome, Outcome::Missed);
    }

    #[test]
    fn corregir_cambia_el_resultado_y_conserva_el_original() {
        let correction = |outcome| Corrected {
            outcome,
            reason: "Hablé con la persona".into(),
            by: Uuid::nil(),
        };
        let mut all = events([
            Started,
            NotReached {
                leg: 1,
                reason: Unreached::NoAnswer,
            },
            Ended,
            correction(Outcome::Answered),
            correction(Outcome::Voicemail),
        ]);
        all.reverse();
        let summary = summarize(&all);
        assert_eq!(summary.outcome, Outcome::Voicemail);
        assert_eq!(summary.original_outcome, Outcome::Missed);
    }
}
