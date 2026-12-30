//! Fax de cada clínica: lo que llega, lo que se envía y quién abre cada documento.
//! Los documentos se guardan cifrados. En la demo no sale ni entra ningún fax de verdad.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::Permission,
    audio::AudioKey,
    audit,
    auth::CurrentUser,
    carriers::{Delivery, FaxCarrier, FaxOutcome},
    clock,
    error::{AppError, ErrorBody},
    faxage::Faxage,
    mail, monitoring,
    routes::AppState,
};

/// Lo que admite un fax corriente. Más grande suele ser un escaneo mal hecho.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_FAXES: i64 = 200;
/// El laboratorio inventado que envía los faxes de la demo.
const DEMO_SENDER: &str = "+17135550142";

/// Con qué se guardan los documentos y por dónde salen.
#[derive(Clone, Debug)]
pub struct FaxService {
    pub key: AudioKey,
    pub carrier: FaxCarrier,
}

pub(crate) fn sealed_name(id: Uuid) -> String {
    format!("fax/{id}")
}

/// Deja un número de Estados Unidos con su prefijo, o nada si no lo es.
pub fn fax_number(text: &str) -> Option<String> {
    let digits: String = text
        .trim()
        .trim_start_matches('+')
        .chars()
        .filter(|letter| !matches!(letter, ' ' | '(' | ')' | '.' | '-'))
        .collect();
    let national = match digits.len() {
        10 => &digits[..],
        11 => digits.strip_prefix('1')?,
        _ => return None,
    };
    let bytes = national.as_bytes();
    (bytes.iter().all(u8::is_ascii_digit) && bytes[0] >= b'2' && bytes[3] >= b'2')
        .then(|| format!("+1{national}"))
}

pub fn is_pdf(document: &[u8]) -> bool {
    document.starts_with(b"%PDF-")
}

/// Cuenta las páginas mirando el documento por encima. Si van comprimidas no las ve, y no dice nada.
pub fn pages(document: &[u8]) -> Option<i32> {
    const TYPE: &[u8] = b"/Type";
    const PAGE: &[u8] = b"/Page";
    let mut count = 0;
    let mut rest = document;
    while let Some(found) = rest.windows(TYPE.len()).position(|part| part == TYPE) {
        rest = &rest[found + TYPE.len()..];
        let name = rest.trim_ascii_start();
        if name.starts_with(PAGE) && !name.get(PAGE.len()).is_some_and(u8::is_ascii_alphabetic) {
            count += 1;
        }
    }
    (count > 0).then_some(count)
}

/// Un documento sencillo, de una página por cada grupo de líneas. Solo letras sin acentos.
pub fn demo_pdf(sheets: &[&[&str]]) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut kids = Vec::new();
    for lines in sheets {
        let mut text = "BT /F1 14 Tf 72 720 Td 20 TL".to_owned();
        for line in *lines {
            let safe: String = line
                .chars()
                .filter(|letter| letter.is_ascii() && !"()\\".contains(*letter))
                .collect();
            text.push_str(&format!(" ({safe}) Tj T*"));
        }
        text.push_str(" ET");
        let page = objects.len() + 1;
        kids.push(format!("{page} 0 R"));
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
            page + 1
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{text}\nendstream",
            text.len()
        ));
    }
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        kids.len()
    );
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (number, object) in (1..).zip(&objects) {
        offsets.push(pdf.len());
        pdf.extend(format!("{number} 0 obj\n{object}\nendobj\n").bytes());
    }
    let start = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        pdf.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    pdf
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum FaxStatus {
    Received,
    /// Entregado al proveedor; todavía no se sabe si llegó.
    Sending,
    Sent,
    Failed,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Fax {
    id: Uuid,
    location_id: Uuid,
    location: String,
    incoming: bool,
    /// El número del otro lado.
    number: String,
    /// Vacío: no se pudieron contar.
    pages: Option<i32>,
    status: FaxStatus,
    at: DateTime<Utc>,
    /// Quién lo envió. Vacío en los recibidos.
    person: Option<String>,
    /// En la ficha de qué paciente está archivado.
    contact_id: Option<Uuid>,
    contact: Option<String>,
    /// Alguien ya abrió este fax recibido.
    is_read: bool,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct FaxClinic {
    id: Uuid,
    name: String,
    /// El fax de la clínica. Vacío: todavía no tiene número.
    number: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct FaxList {
    /// Las clínicas de esta persona que usan el fax.
    clinics: Vec<FaxClinic>,
    /// Del más reciente al más antiguo.
    faxes: Vec<Fax>,
}

const IN_SCOPE: &str = "EXISTS (
    SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
    WHERE s.organization_id = l.organization_id
      AND (s.location_id IS NULL OR s.location_id = l.id))
  AND EXISTS (
    SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'fax')";

#[utoipa::path(get, path = "/api/faxes", responses(
    (status = OK, body = FaxList),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn faxes(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<FaxList>, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    let mut connection = pool.acquire().await?;
    let clinics = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT l.id, l.name, l.fax_number AS number FROM locations l
         WHERE {IN_SCOPE} ORDER BY l.organization_id, l.id"
    )))
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&mut *connection)
    .await?;
    let faxes = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT f.id, f.location_id, l.name AS location, f.incoming, f.number, f.pages, f.status,
                f.at, u.name AS person, f.contact_id, c.name AS contact, f.is_read
         FROM faxes f
         JOIN locations l ON l.id = f.location_id
         LEFT JOIN users u ON u.id = f.sent_by
         LEFT JOIN contacts c ON c.id = f.contact_id
         WHERE {IN_SCOPE}
         ORDER BY f.at DESC, f.id DESC LIMIT {MAX_FAXES}"
    )))
    .bind(&scope.organizations)
    .bind(&scope.locations)
    .fetch_all(&mut *connection)
    .await?;
    audit::listed(
        &mut connection,
        user.id,
        &scope.organizations,
        audit::List::Faxes,
    )
    .await?;
    Ok(Json(FaxList { clinics, faxes }))
}

/// Faxes recibidos que nadie ha abierto.
pub async fn unread(connection: &mut PgConnection, user: &CurrentUser) -> Result<i64, AppError> {
    let scope = user.scope(Permission::SeeContacts)?;
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM faxes f JOIN locations l ON l.id = f.location_id
         WHERE f.incoming AND NOT f.is_read AND {IN_SCOPE}"
    )))
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_one(connection)
    .await?)
}

/// Una clínica que usa el fax y que esta persona atiende. Si no, es como si no existiera.
async fn clinic(
    connection: &mut PgConnection,
    user: &CurrentUser,
    location_id: Uuid,
) -> Result<Uuid, AppError> {
    let organization_id: Uuid = sqlx::query_scalar(
        "SELECT l.organization_id FROM locations l
         WHERE l.id = $1 AND EXISTS (
             SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'fax')",
    )
    .bind(location_id)
    .fetch_optional(connection)
    .await?
    .ok_or(AppError::NotFound)?;
    if user
        .roles_with(Permission::SeeContacts, organization_id, location_id)
        .is_empty()
    {
        return Err(AppError::NotFound);
    }
    Ok(organization_id)
}

/// El paciente tiene que ser de esa misma clínica.
async fn patient(
    connection: &mut PgConnection,
    location_id: Uuid,
    contact_id: Uuid,
) -> Result<(), AppError> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM contacts WHERE id = $1 AND location_id = $2)",
    )
    .bind(contact_id)
    .bind(location_id)
    .fetch_one(connection)
    .await?;
    if found {
        Ok(())
    } else {
        Err(AppError::Invalid("ese paciente no es de esta clínica"))
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Destination {
    /// El número de fax al que va.
    to: String,
    /// En la ficha de qué paciente se archiva.
    contact: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct Sent {
    id: Uuid,
    status: FaxStatus,
}

/// Envía un PDF por fax desde una clínica. El documento va tal cual en el cuerpo.
#[utoipa::path(post, path = "/api/clinics/{id}/faxes", params(("id" = Uuid, Path), Destination),
    request_body(content = Vec<u8>, content_type = "application/pdf"), responses(
    (status = OK, body = Sent),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = PAYLOAD_TOO_LARGE),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn send(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(location_id): Path<Uuid>,
    Query(destination): Query<Destination>,
    document: Bytes,
) -> Result<Json<Sent>, AppError> {
    let service = state.fax.as_deref().ok_or(AppError::NotFound)?;
    let mut tx = state.pool.begin().await?;
    let organization_id = clinic(&mut tx, &user, location_id).await?;
    let to =
        fax_number(&destination.to).ok_or(AppError::Invalid("el número de fax no es válido"))?;
    if !is_pdf(&document) || document.len() > MAX_BYTES {
        return Err(AppError::Invalid(
            "el documento tiene que ser un PDF de hasta 10 MB",
        ));
    }
    if let Some(contact_id) = destination.contact {
        patient(&mut tx, location_id, contact_id).await?;
    }
    let id: Uuid = sqlx::query_scalar("SELECT gen_random_uuid()")
        .fetch_one(&mut *tx)
        .await?;
    let sealed = service.key.seal(&sealed_name(id), document.to_vec())?;
    let now = clock::now(&mut tx).await?;
    sqlx::query(
        "INSERT INTO faxes (id, organization_id, location_id, contact_id, incoming, sent_by,
                            number, pages, status, at, sealed)
         VALUES ($1, $2, $3, $4, false, $5, $6, $7, 'sending', $8, $9)",
    )
    .bind(id)
    .bind(organization_id)
    .bind(location_id)
    .bind(destination.contact)
    .bind(user.id)
    .bind(&to)
    .bind(pages(&document))
    .bind(now)
    .bind(sealed)
    .execute(&mut *tx)
    .await?;
    let (from, is_demo): (Option<String>, bool) = sqlx::query_as(
        "SELECT l.fax_number, o.is_demo FROM locations l
         JOIN organizations o ON o.id = l.organization_id WHERE l.id = $1",
    )
    .bind(location_id)
    .fetch_one(&mut *tx)
    .await?;
    // Queda guardado antes de salir: si el proveedor falla, el intento no se pierde.
    tx.commit().await?;
    // Lo de la demo no sale nunca, y lo de una clínica de verdad no se da por enviado sin proveedor.
    let outcome = match (&service.carrier, is_demo) {
        (_, true) => FaxCarrier::Demo.send("", &to, &document).await,
        (FaxCarrier::Demo, false) => Err(anyhow::anyhow!("no hay proveedor de fax")),
        (carrier, false) => {
            carrier
                .send(from.as_deref().unwrap_or(""), &to, &document)
                .await
        }
    };
    let (status, carrier_ref) = match outcome {
        Ok(FaxOutcome::Done(Delivery::Sent)) => (FaxStatus::Sent, None),
        Ok(FaxOutcome::Done(Delivery::Failed)) => (FaxStatus::Failed, None),
        Ok(FaxOutcome::Queued(reference)) => (FaxStatus::Sending, Some(reference)),
        Err(error) => {
            tracing::error!(?error, "el proveedor de fax no respondió");
            monitoring::report("fax", &monitoring::name_of(&error));
            (FaxStatus::Failed, None)
        }
    };
    sqlx::query("UPDATE faxes SET status = $2, carrier_ref = $3 WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(carrier_ref)
        .execute(&state.pool)
        .await?;
    Ok(Json(Sent { id, status }))
}

#[derive(sqlx::FromRow)]
struct Stored {
    organization_id: Uuid,
    location_id: Uuid,
    contact_id: Option<Uuid>,
    incoming: bool,
}

/// Un fax de una clínica que esta persona atiende y que sigue usando el fax.
async fn stored(
    connection: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<Stored, AppError> {
    let found: Stored = sqlx::query_as(
        "SELECT organization_id, location_id, contact_id, incoming FROM faxes WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or(AppError::NotFound)?;
    clinic(connection, user, found.location_id).await?;
    Ok(found)
}

async fn note(
    tx: &mut PgConnection,
    user: &CurrentUser,
    fax: &Stored,
    contact_id: Option<Uuid>,
    kind: &str,
    detail: serde_json::Value,
) -> sqlx::Result<()> {
    let now = clock::now(tx).await?;
    sqlx::query(
        "INSERT INTO access_log (organization_id, location_id, contact_id, user_id, at, kind, detail)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(fax.organization_id)
    .bind(fax.location_id)
    .bind(contact_id)
    .bind(user.id)
    .bind(now)
    .bind(kind)
    .bind(detail)
    .execute(tx)
    .await?;
    Ok(())
}

/// El documento. Cada vez que alguien lo abre queda anotado.
#[utoipa::path(get, path = "/api/faxes/{id}/file", params(("id" = Uuid, Path)), responses(
    (status = OK, content_type = "application/pdf", body = Vec<u8>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn file(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let service = state.fax.as_deref().ok_or(AppError::NotFound)?;
    let mut tx = state.pool.begin().await?;
    let fax = stored(&mut tx, &user, id).await?;
    // Primero se anota: si no se puede registrar, no se entrega el documento.
    note(
        &mut tx,
        &user,
        &fax,
        fax.contact_id,
        "fax_open",
        json!({ "incoming": fax.incoming }),
    )
    .await?;
    let sealed: Vec<u8> =
        sqlx::query_scalar("UPDATE faxes SET is_read = true WHERE id = $1 RETURNING sealed")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let document = service.key.open(&sealed_name(id), &sealed)?;
    tx.commit().await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"fax.pdf\""),
        ],
        document,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct Filed {
    /// Vacío: lo saca de la ficha en la que estaba.
    contact_id: Option<Uuid>,
}

/// Archiva el fax en la ficha de un paciente de esa clínica, o lo saca de ella.
#[utoipa::path(put, path = "/api/faxes/{id}/contact", params(("id" = Uuid, Path)),
    request_body = Filed, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn file_under(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(filed): Json<Filed>,
) -> Result<StatusCode, AppError> {
    let mut tx = pool.begin().await?;
    let fax = stored(&mut tx, &user, id).await?;
    if fax.contact_id == filed.contact_id {
        return Ok(StatusCode::NO_CONTENT);
    }
    if let Some(contact_id) = filed.contact_id {
        patient(&mut tx, fax.location_id, contact_id).await?;
    }
    sqlx::query("UPDATE faxes SET contact_id = $2 WHERE id = $1")
        .bind(id)
        .bind(filed.contact_id)
        .execute(&mut *tx)
        .await?;
    // Al sacarlo, la línea queda en la ficha de la que sale.
    note(
        &mut tx,
        &user,
        &fax,
        filed.contact_id.or(fax.contact_id),
        "fax_filed",
        json!({ "removed": filed.contact_id.is_none() }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Lo que llega por la línea. Devuelve falso si ese número no es de ninguna clínica que use el fax.
pub async fn receive(
    tx: &mut PgConnection,
    key: &AudioKey,
    dialed: &str,
    from: &str,
    document: Vec<u8>,
    carrier_ref: Option<&str>,
) -> Result<bool, AppError> {
    let found: Option<(Uuid, Uuid, String, Option<String>, String, bool)> = sqlx::query_as(
        "SELECT l.organization_id, l.id, l.name, l.fax_email, o.default_locale, l.fax_attach
         FROM locations l JOIN organizations o ON o.id = l.organization_id
         WHERE l.fax_number = $1 AND EXISTS (
             SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'fax')",
    )
    .bind(dialed)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((organization_id, location_id, location, email, locale, attach)) = found else {
        return Ok(false);
    };
    if !is_pdf(&document) || document.len() > MAX_BYTES {
        return Err(AppError::Invalid(
            "el documento tiene que ser un PDF de hasta 10 MB",
        ));
    }
    let id: Uuid = sqlx::query_scalar("SELECT gen_random_uuid()")
        .fetch_one(&mut *tx)
        .await?;
    let count = pages(&document);
    let sealed = key.seal(&sealed_name(id), document)?;
    let now = clock::now(tx).await?;
    sqlx::query(
        "INSERT INTO faxes (id, organization_id, location_id, incoming, number, pages, status, at, sealed, carrier_ref)
         VALUES ($1, $2, $3, true, $4, $5, 'received', $6, $7, $8)",
    )
    .bind(id)
    .bind(organization_id)
    .bind(location_id)
    .bind(from)
    .bind(count)
    .bind(now)
    .bind(sealed)
    .bind(carrier_ref)
    .execute(&mut *tx)
    .await?;
    if let Some(email) = email {
        // El texto no dice de quién es ni qué dice. El documento solo va si la clínica lo ha pedido.
        let english = locale == "en";
        let subject = if english {
            format!("New fax at {location}")
        } else {
            format!("Fax nuevo en {location}")
        };
        let body = match (english, attach) {
            (true, false) => "A fax has arrived. Open RC Connect to read it.",
            (true, true) => "A fax has arrived: it is attached. It is also in RC Connect.",
            (false, false) => "Ha llegado un fax. Entra en RC Connect para leerlo.",
            (false, true) => "Ha llegado un fax: va adjunto. También está en RC Connect.",
        };
        let document = attach.then_some(id);
        mail::queue_with_fax(tx, organization_id, &email, &subject, body, document).await?;
    }
    Ok(true)
}

/// Cada cuánto se pregunta al proveedor.
const PAUSE: std::time::Duration = std::time::Duration::from_secs(60);

/// Mientras el servidor esté en marcha: recoge lo que llega y pregunta cómo acabó lo enviado.
pub async fn follow(pool: PgPool, service: FaxService) {
    let FaxCarrier::Faxage(faxage) = &service.carrier else {
        return;
    };
    loop {
        if let Err(error) = sync(&pool, &service.key, faxage).await {
            tracing::warn!(?error, "no se pudo poner al día el fax con el proveedor");
            monitoring::report("fax", &monitoring::name_of(&error));
        }
        tokio::time::sleep(PAUSE).await;
    }
}

/// Una pasada: cierra los envíos que el proveedor ya terminó y guarda los faxes que esperan.
pub async fn sync(
    pool: &PgPool,
    key: &AudioKey,
    faxage: &std::sync::Arc<Faxage>,
) -> anyhow::Result<()> {
    let sending: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, carrier_ref FROM faxes
         WHERE NOT incoming AND status = 'sending' AND carrier_ref IS NOT NULL
         ORDER BY at LIMIT 50",
    )
    .fetch_all(pool)
    .await?;
    for (id, job) in sending {
        let status = match faxage.status(&job).await? {
            Some(Delivery::Sent) => FaxStatus::Sent,
            Some(Delivery::Failed) => FaxStatus::Failed,
            None => continue,
        };
        sqlx::query("UPDATE faxes SET status = $2 WHERE id = $1 AND status = 'sending'")
            .bind(id)
            .bind(status)
            .execute(pool)
            .await?;
    }
    for arrival in faxage.waiting().await? {
        // Si se cortó justo después de guardarlo, ya está aquí: solo falta decírselo al proveedor.
        let known: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM faxes WHERE incoming AND carrier_ref = $1)",
        )
        .bind(&arrival.id)
        .fetch_one(pool)
        .await?;
        if !known {
            let ours: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM locations l WHERE l.fax_number = $1 AND EXISTS (
                     SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'fax'))",
            )
            .bind(&arrival.to)
            .fetch_one(pool)
            .await?;
            if !ours {
                // Se queda en el proveedor: nadie de aquí debe verlo.
                tracing::warn!("llegó un fax a un número que no es de ninguna clínica");
                continue;
            }
            let document = faxage.document(&arrival.id).await?;
            let mut tx = pool.begin().await?;
            match receive(
                &mut tx,
                key,
                &arrival.to,
                &arrival.from,
                document,
                Some(&arrival.id),
            )
            .await
            {
                Ok(true) => tx.commit().await?,
                Ok(false) => continue,
                Err(AppError::Invalid(_)) => {
                    tracing::warn!("un fax recibido no es un PDF que se pueda guardar");
                    monitoring::report("fax", "documento no válido");
                    continue;
                }
                Err(error) => anyhow::bail!("no se pudo guardar un fax recibido: {error}"),
            }
        }
        faxage.collected(&arrival.id).await?;
    }
    Ok(())
}

/// Llega un fax inventado a la primera clínica de la demo que tiene fax.
#[utoipa::path(post, path = "/api/demo/faxes", responses(
    (status = NO_CONTENT),
    (status = NOT_FOUND, body = ErrorBody),
))]
pub async fn demo_receive(State(state): State<AppState>) -> Result<StatusCode, AppError> {
    let service = state.fax.as_deref().ok_or(AppError::NotFound)?;
    let mut tx = state.pool.begin().await?;
    let dialed: String = sqlx::query_scalar(
        "SELECT l.fax_number FROM locations l JOIN organizations o ON o.id = l.organization_id
         WHERE o.is_demo AND l.fax_number IS NOT NULL AND EXISTS (
             SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'fax')
         ORDER BY l.id LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let document = demo_pdf(&[
        &[
            "Laboratorio Demo",
            "Resultados de analisis - datos inventados",
            "",
            "Paciente: Ana Ejemplo",
            "Hemograma completo: dentro de lo normal",
        ],
        &["Pagina 2", "Firmado: Dra. Inventada"],
    ]);
    receive(&mut tx, &service.key, &dialed, DEMO_SENDER, document, None).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deja_el_numero_de_fax_con_su_prefijo() {
        for text in [
            "+17135550142",
            "713 555 0142",
            "(713) 555-0142",
            "1.713.555.0142",
        ] {
            assert_eq!(fax_number(text).as_deref(), Some("+17135550142"), "{text}");
        }
        for text in [
            "",
            "555 0142",
            "+44 20 7946 0958",
            "113 555 0142",
            "713 155 0142",
            "713555014a",
            "27135550142",
        ] {
            assert_eq!(fax_number(text), None, "{text}");
        }
    }

    #[test]
    fn cuenta_las_paginas_que_se_ven() {
        assert_eq!(pages(b"%PDF-1.4 << /Type /Pages /Count 2 >> << /Type /Page >> <</Type/Page/Parent 2 0 R>>"), Some(2));
        assert_eq!(pages(b"%PDF-1.7 todo comprimido"), None);
        assert_eq!(pages(b"/Type"), None);
    }

    #[test]
    fn el_documento_de_la_demo_es_un_pdf_con_sus_paginas() {
        let pdf = demo_pdf(&[&["Uno (con) parentesis"], &["Dos"], &["Tres"]]);
        assert!(is_pdf(&pdf));
        assert_eq!(pages(&pdf), Some(3));
        let text = String::from_utf8(pdf).unwrap();
        assert!(text.contains("(Uno con parentesis) Tj"));
        // La tabla del final apunta al principio de cada objeto.
        let start: usize = text
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(text[start..].starts_with("xref\n0 10\n"));
        let first: usize = text[start..].lines().nth(3).unwrap()[..10].parse().unwrap();
        assert!(text[first..].starts_with("1 0 obj"));
        assert!(!is_pdf(b"GIF89a"));
    }
}
