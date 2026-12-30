//! Avisa a dirección cuando un acceso se sale de lo normal: muchas contraseñas incorrectas seguidas
//! en una cuenta, o una persona que abre muchas fichas o escucha muchos audios en poco tiempo.
//! El aviso dice quién, qué, cuándo y dónde, y nada de ningún paciente.

use std::sync::OnceLock;

use chrono::{NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{mail, monitoring, reports};

/// Contraseñas incorrectas seguidas en una misma cuenta que hacen saltar el aviso…
pub const WRONG_PASSWORDS: i64 = 5;
/// …si caben en estos minutos.
pub const WRONG_PASSWORDS_MINUTES: i32 = 15;
/// Fichas de paciente distintas que una persona puede abrir en el plazo sin que se avise.
pub const MAX_RECORDS: i64 = 40;
/// Audios distintos que una persona puede escuchar en el plazo sin que se avise.
pub const MAX_RECORDINGS: i64 = 15;
/// El plazo de fichas y audios, en minutos.
pub const WINDOW_MINUTES: i32 = 60;

/// La dirección pública de la aplicación, para enlazar a Actividad. Sin ella el aviso no lleva enlace.
static APP_URL: OnceLock<String> = OnceLock::new();
const ACTIVITY_PATH: &str = "/actividad";

/// Se llama una vez, al arrancar.
pub fn set_app_url(url: String) {
    let _ = APP_URL.set(url);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Alert {
    /// Muchas contraseñas incorrectas seguidas en su cuenta.
    Passwords,
    /// Abrió muchas fichas de paciente en poco tiempo.
    Records,
    /// Escuchó muchos audios en poco tiempo.
    Recordings,
}

/// Tras anotar una contraseña incorrecta en la cuenta de alguien.
pub async fn wrong_password(connection: &mut PgConnection, user_id: Uuid) {
    watch(connection, user_id, Alert::Passwords).await;
}

/// Tras anotar que alguien abrió una ficha.
pub async fn opened_record(connection: &mut PgConnection, user_id: Uuid) {
    watch(connection, user_id, Alert::Records).await;
}

/// Tras anotar que alguien escuchó un audio.
pub async fn heard(connection: &mut PgConnection, user_id: Uuid) {
    watch(connection, user_id, Alert::Recordings).await;
}

/// Si el aviso falla, lo que la persona estaba haciendo sigue adelante: el registro ya está anotado.
async fn watch(connection: &mut PgConnection, user_id: Uuid, alert: Alert) {
    if let Err(error) = check(connection, user_id, alert).await {
        tracing::warn!(?error, "no se pudo comprobar si hay que avisar a dirección");
        monitoring::report("avisos de acceso", &monitoring::name_of_database(&error));
    }
}

/// Mira si esa persona ha pasado el umbral en alguna empresa y, si hoy no se ha avisado ya, avisa.
async fn check(connection: &mut PgConnection, user_id: Uuid, alert: Alert) -> sqlx::Result<()> {
    // Aparte de lo que esté haciendo quien llama: o queda el aviso entero, con sus correos, o nada.
    let mut tx = connection.begin().await?;
    let over: Vec<(Uuid, Vec<Uuid>)> = match alert {
        // Seguidas: desde la última vez que entró. El orden lo da el número de anotación, porque
        // el reloj de la demo puede estar parado.
        Alert::Passwords => {
            sqlx::query_as(
                "WITH clock AS (SELECT COALESCE((SELECT now FROM demo_clock), now()) AS now)
                 SELECT a.organization_id, ARRAY(
                     SELECT m.location_id FROM memberships m
                     WHERE m.user_id = $1 AND m.organization_id = a.organization_id
                       AND m.location_id IS NOT NULL
                     ORDER BY m.location_id)
                 FROM access_log a, clock
                 WHERE a.user_id = $1 AND a.kind = 'rejected'
                   AND a.at > clock.now - make_interval(mins => $2)
                   AND a.id > COALESCE((
                       SELECT max(s.id) FROM access_log s
                       WHERE s.user_id = $1 AND s.organization_id = a.organization_id
                         AND s.kind = 'sign_in'), 0)
                 GROUP BY a.organization_id HAVING count(*) >= $3",
            )
            .bind(user_id)
            .bind(WRONG_PASSWORDS_MINUTES)
            .bind(WRONG_PASSWORDS)
            .fetch_all(&mut *tx)
            .await?
        }
        Alert::Records => {
            sqlx::query_as(
                "WITH clock AS (SELECT COALESCE((SELECT now FROM demo_clock), now()) AS now)
                 SELECT a.organization_id,
                        COALESCE(array_agg(DISTINCT a.location_id)
                                 FILTER (WHERE a.location_id IS NOT NULL), '{}')
                 FROM access_log a, clock
                 WHERE a.user_id = $1 AND a.kind = 'view'
                   AND a.at > clock.now - make_interval(mins => $2)
                 GROUP BY a.organization_id HAVING count(DISTINCT a.contact_id) > $3",
            )
            .bind(user_id)
            .bind(WINDOW_MINUTES)
            .bind(MAX_RECORDS)
            .fetch_all(&mut *tx)
            .await?
        }
        // Solo los que llegó a oír: los intentos sin permiso ya quedan anotados aparte.
        Alert::Recordings => {
            sqlx::query_as(
                "WITH clock AS (SELECT COALESCE((SELECT now FROM demo_clock), now()) AS now)
                 SELECT a.organization_id, array_agg(DISTINCT a.location_id)
                 FROM recording_access a, clock
                 WHERE a.user_id = $1 AND a.allowed
                   AND a.at > clock.now - make_interval(mins => $2)
                 GROUP BY a.organization_id
                 HAVING count(DISTINCT concat_ws(' ', a.recording_id, a.call_id, a.voicemail)) > $3",
            )
            .bind(user_id)
            .bind(WINDOW_MINUTES)
            .bind(MAX_RECORDINGS)
            .fetch_all(&mut *tx)
            .await?
        }
    };
    for (organization_id, locations) in over {
        raise(&mut tx, organization_id, user_id, alert, &locations).await?;
    }
    tx.commit().await
}

/// Anota el aviso y deja un correo para dirección y para quien supervisa cada clínica donde pasó.
/// El segundo del mismo día no se anota ni se envía.
async fn raise(
    tx: &mut PgConnection,
    organization_id: Uuid,
    user_id: Uuid,
    alert: Alert,
    locations: &[Uuid],
) -> sqlx::Result<()> {
    let saved: Option<(NaiveDateTime, String, String)> = sqlx::query_as(
        "WITH clock AS (SELECT COALESCE((SELECT now FROM demo_clock), now()) AS now),
         saved AS (
             INSERT INTO access_alerts (organization_id, user_id, kind, day, at, location_ids)
             SELECT o.id, u.id, $3, (clock.now AT TIME ZONE o.timezone)::date, clock.now, $4
             FROM organizations o, users u, clock WHERE o.id = $1 AND u.id = $2
             ON CONFLICT (organization_id, user_id, kind, day) DO NOTHING
             RETURNING at)
         SELECT s.at AT TIME ZONE o.timezone, u.name, o.default_locale
         FROM saved s, organizations o, users u WHERE o.id = $1 AND u.id = $2",
    )
    .bind(organization_id)
    .bind(user_id)
    .bind(alert)
    .bind(locations)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((at, person, locale)) = saved else {
        return Ok(());
    };
    let clinics: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM locations WHERE id = ANY($1) ORDER BY name")
            .bind(locations)
            .fetch_all(&mut *tx)
            .await?;
    // Dirección lo recibe todo; supervisión, solo si pasó en su clínica y solo con el nombre de la suya.
    let recipients: Vec<(String, bool, Vec<Uuid>)> = sqlx::query_as(
        "SELECT u.email, bool_or(m.role = 'owner'),
                COALESCE(array_agg(m.location_id) FILTER (WHERE m.role = 'supervisor'), '{}')
         FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.organization_id = $1
           AND (m.role = 'owner' OR (m.role = 'supervisor' AND m.location_id = ANY($2)))
         GROUP BY u.email ORDER BY u.email",
    )
    .bind(organization_id)
    .bind(locations)
    .fetch_all(&mut *tx)
    .await?;
    let link = APP_URL.get().map(|url| format!("{url}{ACTIVITY_PATH}"));
    for (email, owner, own) in recipients {
        let names: Vec<&str> = clinics
            .iter()
            .filter(|(id, _)| owner || own.contains(id))
            .map(|(_, name)| name.as_str())
            .collect();
        let (subject, body) = text(locale == "en", alert, &person, at, &names, link.as_deref());
        mail::queue(tx, organization_id, &email, &subject, &body).await?;
    }
    Ok(())
}

/// «16 dic 2026, 14:05» o «Dec 16, 2026, 2:05 PM», en la hora de la empresa.
fn moment(at: NaiveDateTime, english: bool) -> String {
    let day = reports::day_text(at.date(), english);
    if english {
        let (afternoon, hour) = at.hour12();
        let half = if afternoon { "PM" } else { "AM" };
        format!("{day}, {hour}:{:02} {half}", at.minute())
    } else {
        format!("{day}, {}:{:02}", at.hour(), at.minute())
    }
}

/// El correo, en el idioma de la empresa. Del equipo lleva el nombre; de los pacientes, nada.
fn text(
    english: bool,
    alert: Alert,
    person: &str,
    at: NaiveDateTime,
    clinics: &[&str],
    link: Option<&str>,
) -> (String, String) {
    let when = moment(at, english);
    let (subject, who, what) = match (alert, english) {
        (Alert::Passwords, false) => (
            "Muchas contraseñas incorrectas en una cuenta",
            format!("Cuenta: {person}"),
            format!(
                "Qué: {WRONG_PASSWORDS} contraseñas incorrectas seguidas en menos de {WRONG_PASSWORDS_MINUTES} minutos. No se sabe quién las escribió."
            ),
        ),
        (Alert::Passwords, true) => (
            "Many wrong passwords on one account",
            format!("Account: {person}"),
            format!(
                "What: {WRONG_PASSWORDS} wrong passwords in a row in under {WRONG_PASSWORDS_MINUTES} minutes. There is no way to know who typed them."
            ),
        ),
        (Alert::Records, false) => (
            "Muchas fichas abiertas en poco tiempo",
            format!("Quién: {person}"),
            format!(
                "Qué: abrió más de {MAX_RECORDS} fichas de paciente distintas en {WINDOW_MINUTES} minutos."
            ),
        ),
        (Alert::Records, true) => (
            "Many patient records opened in a short time",
            format!("Who: {person}"),
            format!(
                "What: opened more than {MAX_RECORDS} different patient records in {WINDOW_MINUTES} minutes."
            ),
        ),
        (Alert::Recordings, false) => (
            "Muchos audios escuchados en poco tiempo",
            format!("Quién: {person}"),
            format!(
                "Qué: escuchó más de {MAX_RECORDINGS} audios distintos en {WINDOW_MINUTES} minutos."
            ),
        ),
        (Alert::Recordings, true) => (
            "Many recordings played in a short time",
            format!("Who: {person}"),
            format!(
                "What: listened to more than {MAX_RECORDINGS} different recordings in {WINDOW_MINUTES} minutes."
            ),
        ),
    };
    let place = match (clinics, english) {
        ([], false) => "Clínica: la cuenta vale para toda la empresa".into(),
        ([], true) => "Clinic: the account covers the whole company".into(),
        ([one], false) => format!("Clínica: {one}"),
        ([one], true) => format!("Clinic: {one}"),
        (many, false) => format!("Clínicas: {}", many.join(", ")),
        (many, true) => format!("Clinics: {}", many.join(", ")),
    };
    let look = match (link, english) {
        (Some(link), false) => format!("Míralo en Actividad: {link}"),
        (Some(link), true) => format!("Review it in Activity: {link}"),
        (None, false) => "Míralo en la sección Actividad de la aplicación.".into(),
        (None, true) => "Review it in the Activity section of the app.".into(),
    };
    let once = if english {
        "This alert is not repeated today for this person and this reason."
    } else {
        "Este aviso no se repite hoy para esta persona y este motivo."
    };
    let when = if english {
        format!("When: {when}")
    } else {
        format!("Cuándo: {when}")
    };
    let body = [who, what, when, place, String::new(), look, once.into()].join("\n");
    (subject.into(), body)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn at(hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 16)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn el_correo_dice_quien_que_cuando_y_donde_y_enlaza_a_actividad() {
        let (subject, body) = text(
            false,
            Alert::Records,
            "Lucía Ferrer",
            at(14, 5),
            &["Clínica Jacaranda"],
            Some("https://connect.demo.example/actividad"),
        );
        assert_eq!(subject, "Muchas fichas abiertas en poco tiempo");
        assert_eq!(
            body,
            "Quién: Lucía Ferrer\n\
             Qué: abrió más de 40 fichas de paciente distintas en 60 minutos.\n\
             Cuándo: 16 dic 2026, 14:05\n\
             Clínica: Clínica Jacaranda\n\n\
             Míralo en Actividad: https://connect.demo.example/actividad\n\
             Este aviso no se repite hoy para esta persona y este motivo."
        );
    }

    #[test]
    fn el_correo_sale_en_ingles_si_la_empresa_trabaja_en_ingles() {
        let (subject, body) = text(
            true,
            Alert::Recordings,
            "Jordan Blake",
            at(14, 5),
            &["North Shop", "South Shop"],
            None,
        );
        assert_eq!(subject, "Many recordings played in a short time");
        assert_eq!(
            body,
            "Who: Jordan Blake\n\
             What: listened to more than 15 different recordings in 60 minutes.\n\
             When: Dec 16, 2026, 2:05 PM\n\
             Clinics: North Shop, South Shop\n\n\
             Review it in the Activity section of the app.\n\
             This alert is not repeated today for this person and this reason."
        );
    }

    #[test]
    fn las_contrasenas_incorrectas_no_dicen_quien_las_escribio() {
        let (subject, body) = text(false, Alert::Passwords, "Elena Duarte", at(0, 7), &[], None);
        assert_eq!(subject, "Muchas contraseñas incorrectas en una cuenta");
        assert!(body.starts_with(
            "Cuenta: Elena Duarte\n\
             Qué: 5 contraseñas incorrectas seguidas en menos de 15 minutos. No se sabe quién las escribió.\n\
             Cuándo: 16 dic 2026, 0:07\n\
             Clínica: la cuenta vale para toda la empresa\n"
        ));
        let (_, body) = text(true, Alert::Passwords, "Elena Duarte", at(0, 7), &[], None);
        assert!(body.contains("When: Dec 16, 2026, 12:07 AM"));
    }
}
