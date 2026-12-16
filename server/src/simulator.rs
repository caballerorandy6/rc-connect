//! Llamadas inventadas que siempre salen igual. Emiten los mismos eventos que dará la centralita.

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::calls::{
    Event,
    EventKind::{self, *},
    Target, Unreached,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scenario {
    Answered,
    Busy,
    NoAnswer,
    /// Nadie contesta en el primer destino y sí en el segundo.
    Forwarded,
    Voicemail,
    Failed,
    /// Descuelga una centralita y no consta que hablara una persona.
    PhoneSystem,
}

impl Scenario {
    pub const ALL: [Self; 7] = [
        Self::Answered,
        Self::Busy,
        Self::NoAnswer,
        Self::Forwarded,
        Self::Voicemail,
        Self::Failed,
        Self::PhoneSystem,
    ];

    /// Cada paso con los segundos que pasan desde que entra la llamada.
    fn steps(self) -> Vec<(i64, EventKind)> {
        let ringing = |leg| Ringing {
            leg,
            target: Target::Agent,
        };
        let unreached = |leg, reason| NotReached { leg, reason };
        match self {
            Self::Answered => vec![
                (0, Started),
                (1, ringing(1)),
                (8, EventKind::Answered { leg: 1 }),
                (98, Ended),
            ],
            Self::Busy => vec![(0, Started), (1, unreached(1, Unreached::Busy)), (4, Ended)],
            Self::NoAnswer => vec![
                (0, Started),
                (1, ringing(1)),
                (26, unreached(1, Unreached::NoAnswer)),
                (27, Ended),
            ],
            Self::Forwarded => vec![
                (0, Started),
                (1, ringing(1)),
                (21, unreached(1, Unreached::NoAnswer)),
                (22, ringing(2)),
                (30, EventKind::Answered { leg: 2 }),
                (150, Ended),
            ],
            Self::Voicemail => vec![
                (0, Started),
                (1, ringing(1)),
                (26, unreached(1, Unreached::NoAnswer)),
                (50, VoicemailLeft),
                (51, Ended),
            ],
            Self::Failed => vec![
                (0, Started),
                (1, unreached(1, Unreached::Failed)),
                (2, Ended),
            ],
            Self::PhoneSystem => vec![
                (0, Started),
                (
                    1,
                    Ringing {
                        leg: 1,
                        target: Target::PhoneSystem,
                    },
                ),
                (3, EventKind::Answered { leg: 1 }),
                (40, Ended),
            ],
        }
    }

    pub fn events(self, start: DateTime<Utc>) -> Vec<Event> {
        (0..)
            .zip(self.steps())
            .map(|(sequence, (seconds, kind))| Event {
                key: format!("sim-{sequence}"),
                sequence,
                at: start + TimeDelta::seconds(seconds),
                kind,
            })
            .collect()
    }
}
