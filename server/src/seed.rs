//! Datos inventados de la demo. Ningún nombre corresponde a una clínica real.

use anyhow::{Result, ensure};
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use sqlx::{PgConnection, PgPool, types::Json as Jsonb};
use uuid::Uuid;

use crate::{
    access::Role,
    appointments::{Log, Status},
    auth, clock,
};

/// Pública a propósito: solo abre cuentas inventadas y solo en modo demo.
pub const PASSWORD: &str = "demo-rc-connect";

const CLINICS: [&str; 17] = [
    "Clínica Jacaranda",
    "Clínica Magnolia",
    "Clínica Cedro",
    "Clínica Laurel",
    "Clínica Girasol",
    "Clínica Acacia",
    "Clínica Sauce",
    "Clínica Azahar",
    "Clínica Encino",
    "Clínica Almendro",
    "Clínica Naranjo",
    "Clínica Olivo",
    "Clínica Ciprés",
    "Clínica Tamarindo",
    "Clínica Buganvilia",
    "Clínica Lirio",
    "Clínica Nogal",
];
const WORKSHOPS: [&str; 2] = ["Taller Centro", "Taller Norte"];

const FIRST_NAMES: [&str; 8] = [
    "Ana", "Luis", "Carmen", "Diego", "Rosa", "Iván", "Marta", "Hugo",
];
const LAST_NAMES: [&str; 7] = [
    "Ejemplo",
    "Muestra",
    "Prueba",
    "Ficticio",
    "Modelo",
    "Ensayo",
    "Inventado",
];
const CAMPAIGNS: [Option<&str>; 4] = [
    Some("Google Ads"),
    Some("Facebook"),
    Some("Google Business Profile"),
    None,
];
const CONTACTS_PER_LOCATION: u128 = 3;

/// Empresa, sede (0 = toda la empresa), rol y si puede escuchar grabaciones.
type SeedGrant = (u128, u128, Role, bool);

const PEOPLE: [(&str, &str, &[SeedGrant]); 7] = [
    ("Alex Prado", "alex@demo.example", &[]),
    (
        "Elena Duarte",
        "elena@demo.example",
        &[(1, 0, Role::Owner, true)],
    ),
    (
        "Marcos Vidal",
        "marcos@demo.example",
        &[
            (1, 1, Role::Supervisor, true),
            (1, 2, Role::Supervisor, false),
        ],
    ),
    (
        "Lucía Ferrer",
        "lucia@demo.example",
        &[(1, 1, Role::Reception, false)],
    ),
    (
        "Nadia Soto",
        "nadia@demo.example",
        &[(1, 0, Role::Marketing, false)],
    ),
    (
        "Tomás Rey",
        "tomas@demo.example",
        &[
            (1, 3, Role::Supervisor, true),
            (1, 4, Role::Reception, false),
        ],
    ),
    (
        "Jordan Blake",
        "jordan@demo.example",
        &[(2, 0, Role::Owner, true)],
    ),
];

fn organization_id(organization: u128) -> Uuid {
    Uuid::from_u128(organization << 64)
}

fn location_id(organization: u128, location: u128) -> Uuid {
    Uuid::from_u128((organization << 64) + location)
}

/// Carga los datos solo si todavía no están.
pub async fn ensure_seeded(pool: &PgPool) -> Result<()> {
    let empty: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM users WHERE is_demo)")
        .fetch_one(pool)
        .await?;
    if empty { reset(pool).await } else { Ok(()) }
}

/// Deja la demo siempre en el mismo punto de partida.
pub async fn reset(pool: &PgPool) -> Result<()> {
    let password_hash = tokio::task::spawn_blocking(|| auth::hash_password(PASSWORD)).await??;
    let mut tx = pool.begin().await?;
    // El mismo turno que usan las simulaciones y la lectura de la centralita.
    sqlx::query("SELECT now FROM demo_clock FOR UPDATE")
        .execute(&mut *tx)
        .await?;
    // Dos reinicios a la vez se harían uno detrás de otro.
    sqlx::query("LOCK TABLE organizations IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let real: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM organizations WHERE NOT is_demo)")
            .fetch_one(&mut *tx)
            .await?;
    ensure!(
        !real,
        "la base contiene empresas que no son de demostración; no se reinicia"
    );

    // Estos registros no se borran solos con la empresa.
    sqlx::query("DELETE FROM recording_access")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM access_log")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM access_alerts")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM purges").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM settings_changes")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM organizations")
        .execute(&mut *tx)
        .await?;
    for (number, name, locale, locations) in [
        (1_u128, "Red de Clínicas Demo", "es", &CLINICS[..]),
        (2_u128, "Demo Auto Repair", "en", &WORKSHOPS[..]),
    ] {
        sqlx::query(
            "INSERT INTO organizations (id, name, timezone, default_locale, is_demo)
             VALUES ($1, $2, 'America/Chicago', $3, true)",
        )
        .bind(organization_id(number))
        .bind(name)
        .bind(locale)
        .execute(&mut *tx)
        .await?;
        for (index, location) in (1_u128..).zip(locations) {
            // La demo tiene su propio reloj: lo del mensaje automático vale desde siempre.
            sqlx::query(
                "INSERT INTO locations (id, organization_id, name, missed_call_text_since)
                 VALUES ($1, $2, $3, '2000-01-01')",
            )
            .bind(location_id(number, index))
            .bind(organization_id(number))
            .bind(location)
            .execute(&mut *tx)
            .await?;
            // De lunes a viernes de 8 a 18, y el sábado hasta las 13.
            sqlx::query(
                "INSERT INTO opening_hours (location_id, weekday, opens, closes)
                 SELECT $1, day, '08:00', CASE WHEN day = 6 THEN time '13:00' ELSE '18:00' END
                 FROM generate_series(1, 6) AS day",
            )
            .bind(location_id(number, index))
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO location_modules (location_id, module) VALUES ($1, 'texting')",
            )
            .bind(location_id(number, index))
            .execute(&mut *tx)
            .await?;
            // Cada sede escribe desde su número. A la segunda clínica aún no la han aprobado las operadoras.
            sqlx::query(
                "UPDATE locations SET sms_number = $2, sms_registration = $3 WHERE id = $1",
            )
            .bind(location_id(number, index))
            .bind(format!(
                "+1{}555{:04}",
                if number == 1 { 281 } else { 346 },
                100 + index
            ))
            .bind(if (number, index) == (1, 2) {
                "pending"
            } else {
                "approved"
            })
            .execute(&mut *tx)
            .await?;
            // Solo las clínicas tienen fax. En la primera, recepción recibe el aviso por correo.
            if number == 1 {
                sqlx::query(
                    "WITH fax AS (
                         INSERT INTO location_modules (location_id, module) VALUES ($1, 'fax'))
                     UPDATE locations SET fax_number = $2, fax_email = $3, voicemail_email = $3,
                            report_email = $3
                     WHERE id = $1",
                )
                .bind(location_id(number, index))
                // 555-01xx está reservado para ejemplos en cualquier prefijo.
                .bind(format!("+1832555{:04}", 100 + index))
                .bind((index == 1).then_some("recepcion@demo.example"))
                .execute(&mut *tx)
                .await?;
            }
            if number == 1 {
                seed_tracking(&mut tx, number, index).await?;
            }
            if (number, index) == (1, 1) {
                // El informe de la semana anterior a la demo se da por enviado: el primero llega el lunes.
                sqlx::query(
                    "INSERT INTO weekly_reports (location_id, week_start)
                     VALUES ($1, date_trunc('week', $2 AT TIME ZONE 'America/Chicago')::date - 7)",
                )
                .bind(location_id(number, index))
                .bind(clock::start())
                .execute(&mut *tx)
                .await?;
            }
            sqlx::query("INSERT INTO closed_days (location_id, day) VALUES ($1, '2026-12-25')")
                .bind(location_id(number, index))
                .execute(&mut *tx)
                .await?;
            seed_contacts(&mut tx, number, index).await?;
            let (current, proposed) = monthly_cost(number, index as i64);
            sqlx::query(
                "INSERT INTO location_costs (location_id, current_cents, proposed_cents) VALUES ($1, $2, $3)",
            )
            .bind(location_id(number, index))
            .bind(current)
            .bind(proposed)
            .execute(&mut *tx)
            .await?;
        }
    }
    seed_people(&mut tx, &password_hash).await?;
    seed_appointments(&mut tx).await?;
    // Los mismos números y extensiones que conoce la centralita de la demo.
    for (number, location) in [("8001", 1), ("8002", 3)] {
        sqlx::query(
            "INSERT INTO phone_lines (number, organization_id, location_id) VALUES ($1, $2, $3)",
        )
        .bind(number)
        .bind(organization_id(1))
        .bind(location_id(1, location))
        .execute(&mut *tx)
        .await?;
    }
    for (extension, email) in [
        ("101", "lucia@demo.example"),
        ("102", "marcos@demo.example"),
        ("103", "elena@demo.example"),
        ("104", "tomas@demo.example"),
    ] {
        sqlx::query("UPDATE users SET extension = $1 WHERE email = $2")
            .bind(extension)
            .bind(email)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO demo_clock (now) VALUES ($1) ON CONFLICT (id) DO UPDATE SET now = EXCLUDED.now",
    )
    .bind(clock::start())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Cuotas inventadas. A la última clínica le falta el dato de hoy y, en la segunda empresa,
/// la red ahorra un 15 % pero una sede pagaría más.
fn monthly_cost(organization: u128, location: i64) -> (Option<i64>, i64) {
    match (organization, location) {
        (1, 17) => (None, 11_900),
        (1, _) => (Some(14_000 + location % 5 * 500), 11_900),
        (_, 1) => (Some(10_000), 10_500),
        _ => (Some(20_000), 15_000),
    }
}

/// Los números por origen de una clínica, como los tienen hoy: uno para los anuncios, otro para la
/// ficha de Google y cuatro que se reparten entre quienes visitan la web.
async fn seed_tracking(tx: &mut PgConnection, organization: u128, location: u128) -> Result<()> {
    sqlx::query("UPDATE locations SET site_key = $2 WHERE id = $1")
        .bind(location_id(organization, location))
        .bind(format!("clinica-{location}"))
        .execute(&mut *tx)
        .await?;
    // 555-01xx está reservado para ejemplos; cada tipo de número usa un prefijo de Texas distinto.
    for (prefix, source, campaign) in [
        (936, "google_ads", "Google Ads"),
        (409, "google_profile", "Google Business Profile"),
        (254, "website", "Página web"),
        (430, "website", "Página web"),
        (903, "website", "Página web"),
        (979, "website", "Página web"),
    ] {
        sqlx::query(
            "INSERT INTO tracking_numbers (number, organization_id, location_id, source, campaign)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(format!("+1{prefix}555{:04}", 100 + location))
        .bind(organization_id(organization))
        .bind(location_id(organization, location))
        .bind(source)
        .bind(campaign)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn seed_contacts(tx: &mut PgConnection, organization: u128, location: u128) -> Result<()> {
    for number in 0..CONTACTS_PER_LOCATION {
        // Posición única en toda la demo: las dos sedes de la segunda empresa van detrás.
        let position = ((organization - 1) * 17 + location - 1) * CONTACTS_PER_LOCATION + number;
        let index = position as usize;
        let contact_id = Uuid::from_u128((organization << 64) + (location << 16) + number + 1);
        sqlx::query(
            "INSERT INTO contacts (id, organization_id, location_id, name, phone, notes, campaign)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(contact_id)
        .bind(organization_id(organization))
        .bind(location_id(organization, location))
        .bind(format!(
            "{} {}",
            FIRST_NAMES[index % FIRST_NAMES.len()],
            LAST_NAMES[index % LAST_NAMES.len()]
        ))
        // De 555-0100 a 555-0199: números reservados para ejemplos.
        .bind(format!("+1713555{:04}", 100 + position))
        .bind(if number == 0 {
            "Prefiere que la llamada sea por la tarde."
        } else {
            ""
        })
        .bind(CAMPAIGNS[index % CAMPAIGNS.len()])
        .execute(&mut *tx)
        .await?;
        // La segunda empresa empieza sin movimientos, para enseñar una importación desde cero.
        let has_money = organization == 1;
        // Falta a propósito el gasto de Facebook en una sede: lo desconocido se ve como tal.
        let spend = match CAMPAIGNS[index % CAMPAIGNS.len()] {
            Some("Google Ads") => Some(2_500 + (index as i64 % 5) * 400),
            Some("Facebook") if location != 5 => Some(1_800 + (index as i64 % 3) * 300),
            Some("Google Business Profile") => Some(0),
            _ => None,
        };
        if let (true, Some(spend)) = (has_money, spend) {
            sqlx::query(
                "INSERT INTO campaign_spend (id, organization_id, location_id, campaign, amount_cents, spent_at)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(contact_id)
            .bind(organization_id(organization))
            .bind(location_id(organization, location))
            .bind(CAMPAIGNS[index % CAMPAIGNS.len()])
            .bind(spend)
            .bind(clock::start() - TimeDelta::days(7))
            .execute(&mut *tx)
            .await?;
        }
        if has_money && number < 2 {
            sqlx::query(
                "INSERT INTO payments (id, organization_id, location_id, contact_id, amount_cents, paid_at)
                 VALUES ($1, $2, $3, $1, $4, $5)",
            )
            .bind(contact_id)
            .bind(organization_id(organization))
            .bind(location_id(organization, location))
            .bind(4_500 + (index as i64 % 9) * 1_250)
            .bind(clock::start() - TimeDelta::hours(index as i64 + 1))
            .execute(&mut *tx)
            .await?;
        }
        if has_money && index.is_multiple_of(9) {
            sqlx::query(
                "INSERT INTO refunds (id, organization_id, location_id, payment_id, amount_cents, refunded_at)
                 VALUES ($1, $2, $3, $1, 1500, $4)",
            )
            .bind(contact_id)
            .bind(organization_id(organization))
            .bind(location_id(organization, location))
            .bind(clock::start())
            .execute(&mut *tx)
            .await?;
        }
        if number == 0 {
            sqlx::query(
                "INSERT INTO recordings (id, organization_id, location_id, contact_id)
                 VALUES ($1, $2, $3, $1)",
            )
            .bind(contact_id)
            .bind(organization_id(organization))
            .bind(location_id(organization, location))
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(())
}

/// La primera clínica usa la agenda. Su semana trae de todo: una cita que fue, una que se quedó sin
/// marcar, una a la que no vinieron, una que se movió y otra cancelada. Todas se agendaron en el
/// mostrador: las que salen de una llamada las crean las simulaciones.
async fn seed_appointments(tx: &mut PgConnection) -> Result<()> {
    let (organization, location) = (1, 1);
    sqlx::query("INSERT INTO location_modules (location_id, module) VALUES ($1, 'appointments')")
        .bind(location_id(organization, location))
        .execute(&mut *tx)
        .await?;
    let at = |day: u32, hour: u32, minute: u32| -> DateTime<Utc> {
        // En diciembre, Chicago va seis horas por detrás.
        Utc.with_ymd_and_hms(2026, 12, day, hour + 6, minute, 0)
            .unwrap()
    };
    let lucia = Uuid::from_u128(4);
    let marcos = Uuid::from_u128(3);
    // Paciente (orden en su clínica), cuándo empieza, minutos, con quién, motivo, cuándo se agendó,
    // y cómo acabó: quién la marcó y cuándo.
    type Seeded = (
        u128,
        DateTime<Utc>,
        i32,
        &'static str,
        &'static str,
        DateTime<Utc>,
        Option<(Status, Uuid, DateTime<Utc>)>,
    );
    let appointments: [Seeded; 6] = [
        (
            0,
            at(14, 10, 0),
            30,
            "Dra. Ejemplo",
            "Limpieza",
            at(10, 9, 20),
            Some((Status::Attended, lucia, at(14, 10, 40))),
        ),
        (
            2,
            at(14, 16, 0),
            45,
            "Dr. Muestra",
            "Primera visita",
            at(11, 11, 5),
            None,
        ),
        (
            1,
            at(15, 16, 0),
            30,
            "Dr. Muestra",
            "Revisión",
            at(14, 9, 30),
            Some((Status::Missed, marcos, at(15, 17, 0))),
        ),
        (
            2,
            at(16, 11, 0),
            30,
            "Dra. Ejemplo",
            "Revisión",
            at(15, 10, 10),
            None,
        ),
        (
            0,
            at(17, 9, 30),
            60,
            "Dr. Muestra",
            "Tratamiento",
            at(14, 10, 45),
            None,
        ),
        (
            1,
            at(18, 12, 0),
            30,
            "Dra. Ejemplo",
            "Limpieza",
            at(12, 8, 50),
            Some((Status::Cancelled, lucia, at(15, 14, 0))),
        ),
    ];
    for (number, (contact, starts_at, minutes, provider, reason, booked_at, outcome)) in
        (0_u128..).zip(appointments)
    {
        let id = Uuid::from_u128((organization << 64) + (location << 16) + 0xA00 + number);
        // La del tratamiento se agendó para el miércoles por la tarde y luego se pasó al jueves.
        let moved = (number == 4).then(|| (at(16, 15, 30), at(15, 12, 0)));
        let first = moved.map_or(starts_at, |(first, _)| first);
        sqlx::query(
            "INSERT INTO appointments (id, organization_id, location_id, contact_id, starts_at, minutes,
                                       provider, reason, status, booked_by, booked_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(id)
        .bind(organization_id(organization))
        .bind(location_id(organization, location))
        .bind(Uuid::from_u128((organization << 64) + (location << 16) + contact + 1))
        .bind(starts_at)
        .bind(minutes)
        .bind(provider)
        .bind(reason)
        .bind(outcome.map_or(Status::Booked, |(status, ..)| status))
        .bind(lucia)
        .bind(booked_at)
        .execute(&mut *tx)
        .await?;
        let mut events = vec![(
            booked_at,
            lucia,
            Log::Booked {
                starts_at: first,
                minutes,
                call_id: None,
            },
        )];
        if let Some((from, when)) = moved {
            events.push((
                when,
                lucia,
                Log::Changed {
                    from,
                    to: starts_at,
                    minutes,
                    provider: false,
                    reason: false,
                },
            ));
        }
        if let Some((status, by, when)) = outcome {
            events.push((
                when,
                by,
                Log::Status {
                    from: Status::Booked,
                    to: status,
                },
            ));
        }
        for (when, by, log) in events {
            sqlx::query(
                "INSERT INTO appointment_events (appointment_id, at, user_id, detail) VALUES ($1, $2, $3, $4)",
            )
            .bind(id)
            .bind(when)
            .bind(by)
            .bind(Jsonb(log))
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(())
}

/// Las personas se actualizan en lugar de borrarse: reiniciar la demo no cierra las sesiones.
async fn seed_people(tx: &mut PgConnection, password_hash: &str) -> Result<()> {
    for (number, (name, email, grants)) in (1_u128..).zip(PEOPLE) {
        let user_id = Uuid::from_u128(number);
        sqlx::query(
            "INSERT INTO users (id, name, email, password_hash, is_platform_admin, is_demo)
             VALUES ($1, $2, $3, $4, $5, true)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, email = EXCLUDED.email,
                 password_hash = EXCLUDED.password_hash, is_platform_admin = EXCLUDED.is_platform_admin,
                 must_change_password = false,
                 totp_secret = NULL, totp_pending = NULL, totp_last_step = NULL",
        )
        .bind(user_id)
        .bind(name)
        .bind(email)
        .bind(password_hash)
        .bind(grants.is_empty())
        .execute(&mut *tx)
        .await?;
        for &(organization, location, role, can_hear_recordings) in grants {
            sqlx::query(
                "INSERT INTO memberships (user_id, organization_id, location_id, role, can_hear_recordings)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(user_id)
            .bind(organization_id(organization))
            .bind((location > 0).then(|| location_id(organization, location)))
            .bind(role)
            .bind(can_hear_recordings)
            .execute(&mut *tx)
            .await?;
        }
    }
    // Las cuentas creadas durante la demo se van con ella.
    sqlx::query("DELETE FROM users WHERE is_demo AND id > $1")
        .bind(Uuid::from_u128(PEOPLE.len() as u128))
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM login_attempts")
        .execute(&mut *tx)
        .await?;
    Ok(())
}
