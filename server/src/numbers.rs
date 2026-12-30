//! Los números de teléfono de cada clínica. Los pone quien administra el servicio, cuando la
//! operadora los entrega: la clínica no puede inventarse un número.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::CurrentUser,
    error::{AppError, ErrorBody},
    settings::{self, Changed},
    tracking::Source,
};

/// Un número de Estados Unidos o Canadá con el prefijo del país: «+17135550123».
pub fn is_number(text: &str) -> bool {
    let Some(digits) = text.strip_prefix("+1") else {
        return false;
    };
    let digits = digits.as_bytes();
    digits.len() == 10
        && digits.iter().all(u8::is_ascii_digit)
        // Ni la zona ni la central empiezan por cero o por uno.
        && digits[0] >= b'2'
        && digits[3] >= b'2'
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct Origin {
    number: String,
    source: Source,
    /// El nombre con el que sale en Resultados.
    #[schema(min_length = 1, max_length = 60)]
    campaign: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Numbers {
    /// Los números a los que llaman los pacientes.
    voice: Vec<String>,
    fax_number: Option<String>,
    /// Desde el que escribe la clínica. Puede ser uno de los de voz.
    sms_number: Option<String>,
    /// Los que dicen de dónde viene quien llama: anuncios, ficha de Google y web.
    tracking: Vec<Origin>,
}

/// Por qué no valen esos números juntos, si no valen. Los de teléfono que la clínica ya tenía (`kept`)
/// se conservan como estén: la demo trae números internos de la centralita, sin prefijo.
pub fn problem(numbers: &Numbers, kept: &[String]) -> Option<&'static str> {
    let all = || {
        numbers
            .voice
            .iter()
            .chain(numbers.tracking.iter().map(|origin| &origin.number))
            .chain(&numbers.fax_number)
    };
    if !all().chain(&numbers.sms_number).all(|number| {
        is_number(number) || (kept.contains(number) && numbers.voice.contains(number))
    }) {
        return Some("los números van con el prefijo del país: +17135550123");
    }
    let mut seen = BTreeSet::new();
    if !all().all(|number| seen.insert(number)) {
        return Some("cada número va una sola vez");
    }
    // El de los mensajes puede ser también uno de voz, pero no el del fax ni uno de origen.
    if let Some(sms) = &numbers.sms_number
        && seen.contains(sms)
        && !numbers.voice.contains(sms)
    {
        return Some("el número de los mensajes no puede ser el del fax ni uno de origen");
    }
    if numbers.voice.len() > 5 || numbers.tracking.len() > 40 {
        return Some("son demasiados números para una clínica");
    }
    let named = |origin: &Origin| {
        let name = origin.campaign.trim();
        !name.is_empty() && name.chars().count() <= 60
    };
    if !numbers.tracking.iter().all(named) {
        return Some("cada número de origen lleva un nombre de 1 a 60 caracteres");
    }
    None
}

#[derive(Serialize, ToSchema)]
pub struct PlatformClinic {
    id: Uuid,
    organization: String,
    location: String,
    #[serde(flatten)]
    numbers: Numbers,
}

async fn load(connection: &mut sqlx::PgConnection, id: Uuid) -> sqlx::Result<Numbers> {
    let (fax_number, sms_number): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT fax_number, sms_number FROM locations WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *connection)
            .await?;
    Ok(Numbers {
        voice: sqlx::query_scalar(
            "SELECT number FROM phone_lines WHERE location_id = $1 ORDER BY number",
        )
        .bind(id)
        .fetch_all(&mut *connection)
        .await?,
        fax_number,
        sms_number,
        tracking: sqlx::query_as(
            "SELECT number, source, campaign FROM tracking_numbers WHERE location_id = $1 ORDER BY number",
        )
        .bind(id)
        .fetch_all(&mut *connection)
        .await?,
    })
}

#[utoipa::path(get, path = "/api/platform/clinics", responses(
    (status = OK, body = Vec<PlatformClinic>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn platform_clinics(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<PlatformClinic>>, AppError> {
    if !user.is_platform_admin {
        return Err(AppError::Forbidden);
    }
    let mut connection = pool.acquire().await?;
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT l.id, o.name, l.name FROM locations l JOIN organizations o ON o.id = l.organization_id
         ORDER BY o.id, l.id",
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut clinics = Vec::with_capacity(rows.len());
    for (id, organization, location) in rows {
        clinics.push(PlatformClinic {
            id,
            organization,
            location,
            numbers: load(&mut connection, id).await?,
        });
    }
    Ok(Json(clinics))
}

#[utoipa::path(put, path = "/api/platform/clinics/{id}/numbers", params(("id" = Uuid, Path)),
    request_body = Numbers, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_numbers(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(mut numbers): Json<Numbers>,
) -> Result<StatusCode, AppError> {
    if !user.is_platform_admin {
        return Err(AppError::Forbidden);
    }
    numbers.voice.sort();
    numbers.tracking.sort_by(|a, b| a.number.cmp(&b.number));
    for origin in &mut numbers.tracking {
        origin.campaign = origin.campaign.trim().to_owned();
    }
    let mut tx = pool.begin().await?;
    let organization_id: Uuid =
        sqlx::query_scalar("SELECT organization_id FROM locations WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(AppError::NotFound)?;
    let current = load(&mut tx, id).await?;
    if let Some(problem) = problem(&numbers, &current.voice) {
        return Err(AppError::Invalid(problem));
    }
    if current == numbers {
        return Ok(StatusCode::NO_CONTENT);
    }
    // Ninguno puede ser ya de otra clínica, con el uso que sea.
    let wanted: Vec<&String> = numbers
        .voice
        .iter()
        .chain(numbers.tracking.iter().map(|origin| &origin.number))
        .chain(&numbers.fax_number)
        .chain(&numbers.sms_number)
        .collect();
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM (
                 SELECT number, location_id FROM phone_lines
                 UNION ALL SELECT number, location_id FROM tracking_numbers
                 UNION ALL SELECT fax_number, id FROM locations WHERE fax_number IS NOT NULL
                 UNION ALL SELECT sms_number, id FROM locations WHERE sms_number IS NOT NULL
             ) AS used
             WHERE used.number = ANY($1) AND used.location_id <> $2)",
    )
    .bind(&wanted)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if taken {
        return Err(AppError::Invalid(
            "alguno de esos números ya es de otra clínica",
        ));
    }
    sqlx::query("DELETE FROM phone_lines WHERE location_id = $1 AND number <> ALL($2)")
        .bind(id)
        .bind(&numbers.voice)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO phone_lines (number, organization_id, location_id)
         SELECT unnest($1::text[]), $2, $3 ON CONFLICT (number) DO NOTHING",
    )
    .bind(&numbers.voice)
    .bind(organization_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let kept: Vec<&String> = numbers
        .tracking
        .iter()
        .map(|origin| &origin.number)
        .collect();
    sqlx::query("DELETE FROM tracking_numbers WHERE location_id = $1 AND number <> ALL($2)")
        .bind(id)
        .bind(&kept)
        .execute(&mut *tx)
        .await?;
    for origin in &numbers.tracking {
        sqlx::query(
            "INSERT INTO tracking_numbers (number, organization_id, location_id, source, campaign)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (number) DO UPDATE SET source = EXCLUDED.source, campaign = EXCLUDED.campaign",
        )
        .bind(&origin.number)
        .bind(organization_id)
        .bind(id)
        .bind(origin.source)
        .bind(&origin.campaign)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE locations SET fax_number = $2, sms_number = $3 WHERE id = $1")
        .bind(id)
        .bind(&numbers.fax_number)
        .bind(&numbers.sms_number)
        .execute(&mut *tx)
        .await?;
    settings::note(&mut tx, organization_id, id, user.id, Changed::Numbers).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(voice: &[&str], fax: Option<&str>, sms: Option<&str>, tracking: &[&str]) -> Numbers {
        Numbers {
            voice: voice.iter().map(|n| (*n).to_owned()).collect(),
            fax_number: fax.map(str::to_owned),
            sms_number: sms.map(str::to_owned),
            tracking: tracking
                .iter()
                .map(|n| Origin {
                    number: (*n).to_owned(),
                    source: Source::GoogleAds,
                    campaign: "Google Ads".into(),
                })
                .collect(),
        }
    }

    #[test]
    fn solo_valen_numeros_con_prefijo_y_diez_cifras() {
        assert!(is_number("+17135550123"));
        for bad in [
            "",
            "7135550123",
            "+7135550123",
            "+1713555012",
            "+171355501234",
            "+10135550123",
            "+17131550123",
            "+1713555O123",
            "8001",
            "+527135550123",
        ] {
            assert!(!is_number(bad), "{bad}");
        }
    }

    #[test]
    fn los_numeros_de_una_clinica_no_se_repiten_entre_si() {
        const A: &str = "+17135550101";
        const B: &str = "+17135550102";
        const C: &str = "+17135550103";
        assert_eq!(problem(&numbers(&[], None, None, &[]), &[]), None);
        assert_eq!(problem(&numbers(&[A], Some(B), Some(A), &[C]), &[]), None);
        assert!(problem(&numbers(&["8001"], None, None, &[]), &[]).is_some());
        assert!(problem(&numbers(&[A, A], None, None, &[]), &[]).is_some());
        assert!(problem(&numbers(&[A], Some(A), None, &[]), &[]).is_some());
        assert!(problem(&numbers(&[A], None, None, &[A]), &[]).is_some());
        assert!(problem(&numbers(&[A], Some(B), Some(B), &[]), &[]).is_some());
        assert!(problem(&numbers(&[A], None, Some(C), &[C]), &[]).is_some());
        // El número interno de la demo vale solo si la clínica ya lo tenía, y solo como teléfono.
        let demo = ["8001".to_owned()];
        assert_eq!(
            problem(&numbers(&["8001", A], None, None, &[]), &demo),
            None
        );
        assert!(problem(&numbers(&[A], Some("8001"), None, &[]), &demo).is_some());
        let mut unnamed = numbers(&[A], None, None, &[B]);
        unnamed.tracking[0].campaign = "  ".into();
        assert!(problem(&unnamed, &[]).is_some());
    }
}
