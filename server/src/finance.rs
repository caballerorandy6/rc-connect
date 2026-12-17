//! Resultados por campaña y sede, movimientos de dinero, importación y oferta a las clínicas.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{Permission, Scope},
    audit,
    auth::CurrentUser,
    error::{AppError, ErrorBody},
    money::{ClinicCost, Totals, Verdict, network_savings_bp, parse_cents, verdict},
};

#[derive(sqlx::FromRow)]
struct CampaignRow {
    organization: String,
    campaign: Option<String>,
    contacts: i64,
    calls: i64,
    lost_calls: i64,
    spend_cents: Option<i64>,
    locations_without_spend: i64,
    paid_cents: i64,
    refunded_cents: i64,
}

#[derive(Serialize, ToSchema)]
pub struct Campaign {
    organization: String,
    /// Sin nombre: origen desconocido.
    campaign: Option<String>,
    contacts: i64,
    calls: i64,
    lost_calls: i64,
    /// Vacío: no se sabe. Cero: se sabe que no se gastó.
    spend_cents: Option<i64>,
    /// Sedes con contactos de la campaña y sin gasto anotado.
    locations_without_spend: i64,
    paid_cents: i64,
    refunded_cents: i64,
    net_cents: i64,
    /// Cobrado neto por dólar, en centésimas. Vacío si el gasto es cero o está incompleto.
    return_hundredths: Option<i64>,
}

impl From<CampaignRow> for Campaign {
    fn from(row: CampaignRow) -> Self {
        let totals = Totals {
            spend_cents: row.spend_cents,
            spend_is_complete: row.locations_without_spend == 0,
            paid_cents: row.paid_cents,
            refunded_cents: row.refunded_cents,
        };
        Self {
            net_cents: totals.net_cents(),
            return_hundredths: totals.return_hundredths(),
            organization: row.organization,
            campaign: row.campaign,
            contacts: row.contacts,
            calls: row.calls,
            lost_calls: row.lost_calls,
            spend_cents: row.spend_cents,
            locations_without_spend: row.locations_without_spend,
            paid_cents: row.paid_cents,
            refunded_cents: row.refunded_cents,
        }
    }
}

#[utoipa::path(get, path = "/api/campaigns", responses(
    (status = OK, body = Vec<Campaign>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn campaigns(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Campaign>>, AppError> {
    let scope = user.scope(Permission::SeeCampaigns)?;
    let rows: Vec<CampaignRow> = sqlx::query_as(
        "WITH keys AS (
             SELECT organization_id, location_id, campaign FROM contacts
             UNION SELECT organization_id, location_id, campaign FROM campaign_spend
             -- Quien llama sin ser un contacto cuenta como origen desconocido.
             UNION SELECT organization_id, location_id, NULL FROM calls WHERE contact_id IS NULL),
         parts AS (
             SELECT x.organization_id, x.campaign,
                 (SELECT count(*) FROM contacts c WHERE c.location_id = x.location_id
                     AND c.campaign IS NOT DISTINCT FROM x.campaign) AS contacts,
                 (SELECT count(*) FROM calls k LEFT JOIN contacts c ON c.id = k.contact_id
                     WHERE k.location_id = x.location_id
                       AND c.campaign IS NOT DISTINCT FROM x.campaign) AS calls,
                 (SELECT count(*) FROM calls k LEFT JOIN contacts c ON c.id = k.contact_id
                     WHERE k.location_id = x.location_id
                       AND c.campaign IS NOT DISTINCT FROM x.campaign
                       AND k.outcome IN ('missed', 'voicemail', 'busy', 'failed')) AS lost,
                 (SELECT sum(g.amount_cents) FROM campaign_spend g
                     WHERE g.location_id = x.location_id AND g.campaign = x.campaign) AS spend,
                 (SELECT sum(p.amount_cents) FROM payments p JOIN contacts c ON c.id = p.contact_id
                     WHERE c.location_id = x.location_id
                       AND c.campaign IS NOT DISTINCT FROM x.campaign) AS paid,
                 (SELECT sum(r.amount_cents) FROM refunds r
                     JOIN payments p ON p.id = r.payment_id JOIN contacts c ON c.id = p.contact_id
                     WHERE c.location_id = x.location_id
                       AND c.campaign IS NOT DISTINCT FROM x.campaign) AS refunded
             FROM keys x
             WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = x.organization_id
               AND (s.location_id IS NULL OR s.location_id = x.location_id)))
         SELECT o.name AS organization, parts.campaign, sum(contacts)::bigint AS contacts,
                sum(calls)::bigint AS calls, sum(lost)::bigint AS lost_calls,
                sum(spend)::bigint AS spend_cents,
                count(*) FILTER (WHERE spend IS NULL) AS locations_without_spend,
                COALESCE(sum(paid), 0)::bigint AS paid_cents,
                COALESCE(sum(refunded), 0)::bigint AS refunded_cents
         FROM parts JOIN organizations o ON o.id = parts.organization_id
         GROUP BY o.id, parts.campaign
         ORDER BY o.id, contacts DESC, parts.campaign",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(rows.into_iter().map(Campaign::from).collect()))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct LocationResult {
    id: Uuid,
    location: String,
    contacts: i64,
    calls: i64,
    lost_calls: i64,
    unconfirmed_calls: i64,
    open_tasks: i64,
}

#[utoipa::path(get, path = "/api/locations", responses(
    (status = OK, body = Vec<LocationResult>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn locations(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<LocationResult>>, AppError> {
    let scope = user.scope(Permission::SeeCampaigns)?;
    let rows = sqlx::query_as(
        "SELECT l.id, l.name AS location,
                (SELECT count(*) FROM contacts WHERE location_id = l.id) AS contacts,
                count(k.id) AS calls,
                count(*) FILTER (WHERE k.outcome IN ('missed', 'voicemail', 'busy', 'failed')) AS lost_calls,
                count(*) FILTER (WHERE k.outcome = 'unconfirmed') AS unconfirmed_calls,
                count(*) FILTER (WHERE t.status = 'open') AS open_tasks
         FROM locations l
         LEFT JOIN calls k ON k.location_id = l.id
         LEFT JOIN tasks t ON t.call_id = k.id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         GROUP BY l.id ORDER BY l.organization_id, l.id",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(rows))
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum EntryKind {
    #[serde(alias = "gasto")]
    Spend,
    #[serde(alias = "pago")]
    Payment,
    // Va detrás de los pagos: una devolución necesita el suyo.
    #[serde(alias = "reembolso")]
    Refund,
}

/// Un movimiento: la suma de todos da los totales de las campañas.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Entry {
    id: Uuid,
    kind: EntryKind,
    at: DateTime<Utc>,
    location: String,
    campaign: Option<String>,
    /// Vacío en los gastos.
    contact: Option<String>,
    amount_cents: i64,
}

#[utoipa::path(get, path = "/api/ledger", responses(
    (status = OK, body = Vec<Entry>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn ledger(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Entry>>, AppError> {
    let scope = user.scope(Permission::SeePayments)?;
    let entries = sqlx::query_as(
        "SELECT e.id, e.kind, e.at, l.name AS location, e.campaign, e.contact, e.amount_cents
         FROM (
             SELECT id, 'spend' AS kind, spent_at AS at, organization_id, location_id, campaign,
                    NULL AS contact, amount_cents
             FROM campaign_spend
             UNION ALL
             SELECT p.id, 'payment', p.paid_at, p.organization_id, p.location_id, c.campaign,
                    c.name, p.amount_cents
             FROM payments p JOIN contacts c ON c.id = p.contact_id
             UNION ALL
             SELECT r.id, 'refund', r.refunded_at, r.organization_id, r.location_id, c.campaign,
                    c.name, r.amount_cents
             FROM refunds r JOIN payments p ON p.id = r.payment_id
             JOIN contacts c ON c.id = p.contact_id
         ) e JOIN locations l ON l.id = e.location_id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = e.organization_id
               AND (s.location_id IS NULL OR s.location_id = e.location_id))
         ORDER BY e.at DESC, e.kind, e.id",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&pool)
    .await?;
    Ok(Json(entries))
}

const MAX_ROWS: usize = 2_000;
const MAX_TEXT: usize = 100;

#[derive(Deserialize, ToSchema)]
pub struct Import {
    /// Columnas: id, kind, date, location, reference, amount. La referencia es la campaña de un
    /// gasto, el teléfono de quien paga o el id del pago que se devuelve.
    csv: String,
    /// Comprueba el archivo sin guardar nada.
    preview: bool,
}

#[derive(Debug, Deserialize)]
struct ImportRow {
    id: String,
    #[serde(alias = "tipo")]
    kind: EntryKind,
    #[serde(alias = "fecha")]
    date: String,
    #[serde(alias = "sede")]
    location: String,
    #[serde(alias = "referencia")]
    reference: String,
    #[serde(alias = "importe")]
    amount: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    BadRow,
    BadDate,
    BadAmount,
    UnknownLocation,
    UnknownContact,
    UnknownPayment,
    /// Ese id ya existe con otros datos.
    ConflictingId,
    RefundTooLarge,
}

#[derive(Serialize, ToSchema)]
pub struct ImportError {
    line: u64,
    problem: Problem,
}

#[derive(Default, Serialize, ToSchema)]
pub struct ImportReport {
    added: usize,
    /// Ya estaban, con los mismos datos.
    unchanged: usize,
    /// Con un solo error no se guarda nada.
    errors: Vec<ImportError>,
    saved: bool,
}

enum Saved {
    /// En esta clínica.
    Added(Uuid),
    Unchanged,
}

#[utoipa::path(post, path = "/api/ledger/import", request_body = Import, responses(
    (status = OK, body = ImportReport),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn import(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Json(body): Json<Import>,
) -> Result<Json<ImportReport>, AppError> {
    let scope = user.scope(Permission::SeePayments)?;
    let mut report = ImportReport::default();
    let mut rows = Vec::new();
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(body.csv.trim_start_matches('\u{feff}').as_bytes());
    let headers = reader.headers().cloned().unwrap_or_default();
    for (index, record) in reader.records().enumerate() {
        if index == MAX_ROWS {
            return Err(AppError::Invalid("el archivo pasa de 2.000 filas"));
        }
        let parsed = record.map(|record| {
            let line = record.position().map_or(0, csv::Position::line);
            (line, record.deserialize::<ImportRow>(Some(&headers)))
        });
        match parsed {
            Ok((line, Ok(row))) => rows.push((line, row)),
            Ok((line, Err(_))) => report.errors.push(ImportError {
                line,
                problem: Problem::BadRow,
            }),
            Err(error) => report.errors.push(ImportError {
                line: error.position().map_or(0, csv::Position::line),
                problem: Problem::BadRow,
            }),
        }
    }
    if rows.is_empty() && report.errors.is_empty() {
        return Err(AppError::Invalid("el archivo no tiene filas"));
    }
    // Siempre en el mismo orden: dos importaciones a la vez no se bloquean entre sí.
    rows.sort_by(|(line, row), (other_line, other)| {
        (row.kind, &row.id, line).cmp(&(other.kind, &other.id, other_line))
    });

    let mut added: BTreeMap<Uuid, i32> = BTreeMap::new();
    let mut tx = pool.begin().await?;
    for (line, row) in &rows {
        match save(&mut tx, &scope, row).await? {
            Ok(Saved::Added(location_id)) => {
                report.added += 1;
                *added.entry(location_id).or_default() += 1;
            }
            Ok(Saved::Unchanged) => report.unchanged += 1,
            Err(problem) => report.errors.push(ImportError {
                line: *line,
                problem,
            }),
        }
    }
    report.errors.sort_by_key(|error| error.line);
    if !body.preview && report.errors.is_empty() {
        for (location_id, count) in added {
            audit::imported(&mut tx, user.id, location_id, count).await?;
        }
        tx.commit().await?;
        report.saved = true;
    }
    Ok(Json(report))
}

async fn save(
    tx: &mut PgConnection,
    scope: &Scope,
    row: &ImportRow,
) -> sqlx::Result<Result<Saved, Problem>> {
    let fits = |text: &str| (1..=MAX_TEXT).contains(&text.chars().count());
    if !fits(&row.id) || !fits(&row.reference) {
        return Ok(Err(Problem::BadRow));
    }
    let Ok(date) = NaiveDate::parse_from_str(&row.date, "%Y-%m-%d") else {
        return Ok(Err(Problem::BadDate));
    };
    // Mediodía en Houston, más o menos: el día no cambia al mostrarlo allí.
    let at = date
        .and_time(NaiveTime::from_hms_opt(18, 0, 0).unwrap_or_default())
        .and_utc();
    let amount =
        parse_cents(&row.amount).filter(|cents| *cents > 0 || row.kind == EntryKind::Spend);
    let Some(amount) = amount else {
        return Ok(Err(Problem::BadAmount));
    };
    let places: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.organization_id, l.id FROM locations l
         WHERE l.name = $3 AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))",
    )
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .bind(&row.location)
    .fetch_all(&mut *tx)
    .await?;
    let [(organization_id, location_id)] = places[..] else {
        return Ok(Err(Problem::UnknownLocation));
    };

    // Cada consulta añade la fila o, si el id ya estaba, dice si los datos son los mismos.
    let (insert, same, owner) = match row.kind {
        EntryKind::Spend => (
            "INSERT INTO campaign_spend (organization_id, location_id, external_id, amount_cents, spent_at, campaign)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (organization_id, external_id) DO NOTHING",
            "SELECT EXISTS (SELECT 1 FROM campaign_spend WHERE organization_id = $1 AND location_id = $2
                 AND external_id = $3 AND amount_cents = $4 AND spent_at = $5 AND campaign = $6)",
            None,
        ),
        EntryKind::Payment => {
            let people: Vec<Uuid> =
                sqlx::query_scalar("SELECT id FROM contacts WHERE location_id = $1 AND phone = $2")
                    .bind(location_id)
                    .bind(&row.reference)
                    .fetch_all(&mut *tx)
                    .await?;
            let [contact_id] = people[..] else {
                return Ok(Err(Problem::UnknownContact));
            };
            (
                "INSERT INTO payments (organization_id, location_id, external_id, amount_cents, paid_at, contact_id)
                 VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (organization_id, external_id) DO NOTHING",
                "SELECT EXISTS (SELECT 1 FROM payments WHERE organization_id = $1 AND location_id = $2
                     AND external_id = $3 AND amount_cents = $4 AND paid_at = $5 AND contact_id = $6)",
                Some(contact_id),
            )
        }
        EntryKind::Refund => {
            // El bloqueo evita que dos devoluciones a la vez superen el pago.
            let payment: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM payments WHERE organization_id = $1 AND location_id = $2
                     AND external_id = $3 FOR UPDATE",
            )
            .bind(organization_id)
            .bind(location_id)
            .bind(&row.reference)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(payment_id) = payment else {
                return Ok(Err(Problem::UnknownPayment));
            };
            (
                "INSERT INTO refunds (organization_id, location_id, external_id, amount_cents, refunded_at, payment_id)
                 VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (organization_id, external_id) DO NOTHING",
                "SELECT EXISTS (SELECT 1 FROM refunds WHERE organization_id = $1 AND location_id = $2
                     AND external_id = $3 AND amount_cents = $4 AND refunded_at = $5 AND payment_id = $6)",
                Some(payment_id),
            )
        }
    };
    let run = |sql: &'static str| {
        let query = sqlx::query(sql)
            .bind(organization_id)
            .bind(location_id)
            .bind(&row.id)
            .bind(amount)
            .bind(at);
        match owner {
            Some(id) => query.bind(id),
            None => query.bind(&row.reference),
        }
    };
    if run(insert).execute(&mut *tx).await?.rows_affected() == 0 {
        let same: bool = sqlx::Row::get(&run(same).fetch_one(&mut *tx).await?, 0);
        return Ok(if same {
            Ok(Saved::Unchanged)
        } else {
            Err(Problem::ConflictingId)
        });
    }
    if let (EntryKind::Refund, Some(payment_id)) = (row.kind, owner) {
        let too_large: bool = sqlx::query_scalar(
            "SELECT (SELECT sum(amount_cents) FROM refunds WHERE payment_id = $1) > amount_cents
             FROM payments WHERE id = $1",
        )
        .bind(payment_id)
        .fetch_one(&mut *tx)
        .await?;
        if too_large {
            return Ok(Err(Problem::RefundTooLarge));
        }
    }
    Ok(Ok(Saved::Added(location_id)))
}

#[derive(sqlx::FromRow)]
struct CostRow {
    organization: String,
    location_id: Uuid,
    location: String,
    current_cents: Option<i64>,
    proposed_cents: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct ClinicOffer {
    location_id: Uuid,
    location: String,
    /// Vacío: no se sabe.
    current_cents: Option<i64>,
    proposed_cents: Option<i64>,
    /// En centésimas de punto: 1.500 es el 15 %.
    savings_bp: Option<i64>,
    verdict: Verdict,
}

#[derive(Serialize, ToSchema)]
pub struct Offer {
    organization: String,
    /// El de la clínica que peor sale: el ahorro de la red no lo compensa.
    verdict: Verdict,
    network_savings_bp: Option<i64>,
    clinics: Vec<ClinicOffer>,
}

#[utoipa::path(get, path = "/api/offer", responses(
    (status = OK, body = Vec<Offer>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn offer(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Offer>>, AppError> {
    let scope = user.scope(Permission::SeePayments)?;
    let rows: Vec<CostRow> = sqlx::query_as(
        "SELECT o.name AS organization, l.id AS location_id, l.name AS location,
                e.current_cents, e.proposed_cents
         FROM locations l
         JOIN organizations o ON o.id = l.organization_id
         LEFT JOIN location_costs e ON e.location_id = l.id
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY o.id, l.id",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&pool)
    .await?;
    let offers = rows
        .chunk_by(|a, b| a.organization == b.organization)
        .map(|group| {
            let costs: Vec<ClinicCost> = group
                .iter()
                .map(|row| ClinicCost {
                    current_cents: row.current_cents,
                    proposed_cents: row.proposed_cents,
                })
                .collect();
            Offer {
                organization: group[0].organization.clone(),
                verdict: verdict(&costs),
                network_savings_bp: network_savings_bp(&costs),
                clinics: group
                    .iter()
                    .zip(&costs)
                    .map(|(row, cost)| ClinicOffer {
                        location_id: row.location_id,
                        location: row.location.clone(),
                        current_cents: cost.current_cents,
                        proposed_cents: cost.proposed_cents,
                        savings_bp: cost.savings_bp(),
                        verdict: cost.verdict(),
                    })
                    .collect(),
            }
        });
    Ok(Json(offers.collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct MonthlyCost {
    #[schema(minimum = 0, maximum = 10_000_000)]
    current_cents: Option<i64>,
    #[schema(minimum = 0, maximum = 10_000_000)]
    proposed_cents: Option<i64>,
}

#[utoipa::path(put, path = "/api/offer/{id}", params(("id" = Uuid, Path)),
    request_body = MonthlyCost, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_cost(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<MonthlyCost>,
) -> Result<StatusCode, AppError> {
    let scope = user.scope(Permission::SeePayments)?;
    let valid = |cents: Option<i64>| cents.is_none_or(|cents| (0..=10_000_000).contains(&cents));
    if !valid(body.current_cents) || !valid(body.proposed_cents) {
        return Err(AppError::Invalid(
            "la cuota debe estar entre 0 y 100.000 USD",
        ));
    }
    let mut tx = pool.begin().await?;
    // Con turno: dos cambios a la vez anotan cada uno lo que encontró.
    let before: Option<audit::Costs> = sqlx::query_as(
        "SELECT c.current_cents, c.proposed_cents
         FROM locations l LEFT JOIN location_costs c ON c.location_id = l.id
         WHERE l.id = $1 FOR UPDATE OF l",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let saved = sqlx::query(
        "INSERT INTO location_costs (location_id, current_cents, proposed_cents)
         SELECT l.id, $4, $5 FROM locations l WHERE l.id = $3 AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ON CONFLICT (location_id) DO UPDATE
             SET current_cents = EXCLUDED.current_cents, proposed_cents = EXCLUDED.proposed_cents",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .bind(id)
    .bind(body.current_cents)
    .bind(body.proposed_cents)
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    let after = (body.current_cents, body.proposed_cents);
    audit::cost_changed(&mut tx, user.id, id, before.unwrap_or_default(), after).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
