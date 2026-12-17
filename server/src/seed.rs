//! Datos inventados de la demo. Ningún nombre corresponde a una clínica real.

use anyhow::{Result, ensure};
use chrono::TimeDelta;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{access::Role, auth, clock};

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
            sqlx::query("INSERT INTO locations (id, organization_id, name) VALUES ($1, $2, $3)")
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

/// Las personas se actualizan en lugar de borrarse: reiniciar la demo no cierra las sesiones.
async fn seed_people(tx: &mut PgConnection, password_hash: &str) -> Result<()> {
    for (number, (name, email, grants)) in (1_u128..).zip(PEOPLE) {
        let user_id = Uuid::from_u128(number);
        sqlx::query(
            "INSERT INTO users (id, name, email, password_hash, is_platform_admin, is_demo)
             VALUES ($1, $2, $3, $4, $5, true)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, email = EXCLUDED.email,
                 password_hash = EXCLUDED.password_hash, is_platform_admin = EXCLUDED.is_platform_admin",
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
    sqlx::query("DELETE FROM login_attempts")
        .execute(&mut *tx)
        .await?;
    Ok(())
}
