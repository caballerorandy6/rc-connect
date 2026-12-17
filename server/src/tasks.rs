//! Reglas de la bandeja: qué llamadas dejan tarea, cuál va primero y quién puede hacer qué.

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::calls::Outcome;

const CALLBACK_MINUTES: i64 = 15;
const REVIEW_MINUTES: i64 = 60;
const MAX_DAYS_AHEAD: i64 = 365;
const MAX_TEXT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum TaskKind {
    /// Hay que devolver la llamada.
    Callback,
    /// Hay que comprobar si alguien habló con la persona.
    Review,
}

impl TaskKind {
    pub fn for_outcome(outcome: Outcome) -> Option<Self> {
        match outcome {
            Outcome::Missed | Outcome::Busy | Outcome::Failed | Outcome::Voicemail => {
                Some(Self::Callback)
            }
            Outcome::Unconfirmed => Some(Self::Review),
            Outcome::Answered | Outcome::InProgress => None,
        }
    }

    pub fn due(self, opened_at: DateTime<Utc>) -> DateTime<Utc> {
        opened_at
            + TimeDelta::minutes(match self {
                Self::Callback => CALLBACK_MINUTES,
                Self::Review => REVIEW_MINUTES,
            })
    }
}

/// Por qué una tarea pide atención.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Overdue,
    LeftMessage,
    /// La misma persona llamó más de una vez sin que nadie contestara.
    CalledAgain,
    /// Llamó con la clínica cerrada.
    AfterHours,
}

pub fn reasons(
    due_at: DateTime<Utc>,
    left_message: bool,
    called_again: bool,
    after_hours: bool,
    now: DateTime<Utc>,
) -> Vec<Reason> {
    [
        (due_at <= now, Reason::Overdue),
        (left_message, Reason::LeftMessage),
        (called_again, Reason::CalledAgain),
        (after_hours, Reason::AfterHours),
    ]
    .into_iter()
    .filter_map(|(applies, reason)| applies.then_some(reason))
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AttemptResult {
    Contacted,
    NoAnswer,
    Busy,
    Voicemail,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Claim,
    Release,
    Attempt {
        result: AttemptResult,
        note: Option<String>,
    },
    FollowUp {
        at: DateTime<Utc>,
    },
    Book {
        at: DateTime<Utc>,
    },
    Dismiss {
        reason: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("otra persona ya tiene esta tarea")]
    Taken,
    #[error("toma la tarea antes de trabajar en ella")]
    NotYours,
    #[error("la tarea ya está cerrada")]
    Closed,
    #[error("elige una fecha futura, dentro de un año")]
    BadDate,
    #[error("escribe un texto de hasta 500 caracteres")]
    BadText,
}

#[derive(Clone, Copy, Debug)]
pub struct Actor {
    pub id: Uuid,
    /// Supervisión y dirección pueden soltar tareas de otras personas.
    pub manages: bool,
}

pub fn check(
    action: &Action,
    actor: Actor,
    assignee: Option<Uuid>,
    open: bool,
    now: DateTime<Utc>,
) -> Result<(), Refusal> {
    if !open {
        return Err(Refusal::Closed);
    }
    let mine = assignee == Some(actor.id);
    match action {
        Action::Claim if assignee.is_some() && !mine => return Err(Refusal::Taken),
        Action::Claim => return Ok(()),
        Action::Release if assignee.is_some() && actor.manages => return Ok(()),
        _ if !mine => return Err(Refusal::NotYours),
        _ => {}
    }
    let good_date = |at| at > now && at <= now + TimeDelta::days(MAX_DAYS_AHEAD);
    let good_text = |text: &str| !text.trim().is_empty() && text.chars().count() <= MAX_TEXT;
    match action {
        Action::FollowUp { at } | Action::Book { at } if !good_date(*at) => Err(Refusal::BadDate),
        Action::Dismiss { reason } if !good_text(reason) => Err(Refusal::BadText),
        Action::Attempt {
            note: Some(note), ..
        } if !good_text(note) => Err(Refusal::BadText),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock;

    const ME: Actor = Actor {
        id: Uuid::from_u128(1),
        manages: false,
    };
    const BOSS: Actor = Actor {
        id: Uuid::from_u128(2),
        manages: true,
    };

    fn attempt(note: Option<&str>) -> Action {
        Action::Attempt {
            result: AttemptResult::NoAnswer,
            note: note.map(Into::into),
        }
    }

    fn try_it(action: &Action, actor: Actor, assignee: Option<Uuid>) -> Result<(), Refusal> {
        check(action, actor, assignee, true, clock::start())
    }

    #[test]
    fn solo_dejan_tarea_las_llamadas_sin_contacto_confirmado() {
        for (outcome, kind) in [
            (Outcome::Missed, Some(TaskKind::Callback)),
            (Outcome::Busy, Some(TaskKind::Callback)),
            (Outcome::Failed, Some(TaskKind::Callback)),
            (Outcome::Voicemail, Some(TaskKind::Callback)),
            (Outcome::Unconfirmed, Some(TaskKind::Review)),
            (Outcome::Answered, None),
            (Outcome::InProgress, None),
        ] {
            assert_eq!(TaskKind::for_outcome(outcome), kind, "{outcome:?}");
        }
    }

    #[test]
    fn explica_por_que_una_tarea_es_prioritaria() {
        let now = clock::start();
        let later = now + TimeDelta::seconds(1);
        assert_eq!(reasons(later, false, false, false, now), []);
        assert_eq!(reasons(now, false, false, false, now), [Reason::Overdue]);
        assert_eq!(
            reasons(now, true, true, true, now),
            [
                Reason::Overdue,
                Reason::LeftMessage,
                Reason::CalledAgain,
                Reason::AfterHours
            ]
        );
    }

    #[test]
    fn una_tarea_libre_se_toma_y_una_ajena_no() {
        assert_eq!(try_it(&Action::Claim, ME, None), Ok(()));
        assert_eq!(try_it(&Action::Claim, ME, Some(ME.id)), Ok(()));
        assert_eq!(
            try_it(&Action::Claim, ME, Some(BOSS.id)),
            Err(Refusal::Taken)
        );
        assert_eq!(
            try_it(&Action::Claim, BOSS, Some(ME.id)),
            Err(Refusal::Taken)
        );
    }

    #[test]
    fn solo_trabaja_quien_la_tiene() {
        let tomorrow = clock::start() + TimeDelta::days(1);
        for action in [
            attempt(None),
            Action::FollowUp { at: tomorrow },
            Action::Book { at: tomorrow },
            Action::Dismiss {
                reason: "Publicidad".into(),
            },
        ] {
            assert_eq!(try_it(&action, ME, Some(ME.id)), Ok(()), "{action:?}");
            assert_eq!(
                try_it(&action, ME, None),
                Err(Refusal::NotYours),
                "{action:?}"
            );
            assert_eq!(
                try_it(&action, BOSS, Some(ME.id)),
                Err(Refusal::NotYours),
                "{action:?}"
            );
        }
    }

    #[test]
    fn supervision_puede_soltar_la_tarea_de_otra_persona() {
        assert_eq!(try_it(&Action::Release, ME, Some(ME.id)), Ok(()));
        assert_eq!(try_it(&Action::Release, BOSS, Some(ME.id)), Ok(()));
        assert_eq!(
            try_it(&Action::Release, ME, Some(BOSS.id)),
            Err(Refusal::NotYours)
        );
        assert_eq!(try_it(&Action::Release, BOSS, None), Err(Refusal::NotYours));
    }

    #[test]
    fn una_tarea_cerrada_no_admite_cambios() {
        for action in [Action::Claim, Action::Release, attempt(None)] {
            let result = check(&action, ME, Some(ME.id), false, clock::start());
            assert_eq!(result, Err(Refusal::Closed), "{action:?}");
        }
    }

    #[test]
    fn rechaza_fechas_pasadas_y_textos_vacios_o_largos() {
        let now = clock::start();
        for at in [now, now - TimeDelta::days(1), now + TimeDelta::days(366)] {
            assert_eq!(
                try_it(&Action::FollowUp { at }, ME, Some(ME.id)),
                Err(Refusal::BadDate)
            );
            assert_eq!(
                try_it(&Action::Book { at }, ME, Some(ME.id)),
                Err(Refusal::BadDate)
            );
        }
        for reason in ["  ".to_owned(), "x".repeat(501)] {
            let dismiss = Action::Dismiss { reason };
            assert_eq!(try_it(&dismiss, ME, Some(ME.id)), Err(Refusal::BadText));
        }
        let long = "x".repeat(501);
        assert_eq!(
            try_it(&attempt(Some(&long)), ME, Some(ME.id)),
            Err(Refusal::BadText)
        );
        assert_eq!(
            try_it(&attempt(Some("Vuelve a las 5")), ME, Some(ME.id)),
            Ok(())
        );
    }
}
