//! Ajustes de cada clínica: horario, días cerrados y menú del teléfono.

use std::collections::BTreeSet;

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
    access::Permission,
    auth::CurrentUser,
    clock,
    error::{AppError, ErrorBody},
    hours::{self, Week},
    mail,
    modules::{self, Module},
    numbers, reports,
    texting::SmsRegistration,
};

const MAX_CLOSED_DAYS: usize = 60;

#[derive(Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct OpenDay {
    /// De lunes (1) a domingo (7).
    #[schema(minimum = 1, maximum = 7)]
    weekday: i16,
    #[schema(value_type = String, example = "08:00")]
    opens: NaiveTime,
    #[schema(value_type = String, example = "18:00")]
    closes: NaiveTime,
}

/// De fábrica, el fax va adjunto al aviso.
fn attached() -> bool {
    true
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct PhoneSettings {
    /// Los días que abre. Vacío: sin horario, siempre suena.
    days: Vec<OpenDay>,
    closed_days: BTreeSet<NaiveDate>,
    /// Ofrece «citas» y «facturación» antes de sonar.
    menu: bool,
    /// Graba las conversaciones. Quien llama oye antes un aviso.
    record: bool,
    /// Las partes de la aplicación que usa esta clínica. Solo dirección las cambia.
    modules: BTreeSet<Module>,
    /// A quién se avisa por correo cuando llega un fax. Vacío: a nadie.
    fax_email: Option<String>,
    /// El aviso de un fax lleva el documento adjunto. Si no, solo dice que ha llegado.
    #[serde(default = "attached")]
    fax_attach: bool,
    /// A quién se avisa por correo cuando dejan un mensaje de voz. Vacío: a nadie.
    voicemail_email: Option<String>,
    /// A quién se envía cada lunes el informe de la semana. Vacío: a nadie.
    report_email: Option<String>,
    /// Si en la clínica nadie contesta, suena en esta otra antes de ir al buzón. Vacío: buzón.
    #[serde(default)]
    forward_unanswered_to: Option<Uuid>,
    /// Con la clínica cerrada, suena en esta otra antes de ir al buzón. Vacío: buzón.
    #[serde(default)]
    forward_closed_to: Option<Uuid>,
    /// El teléfono de guardia: con la clínica cerrada, suena ahí antes que nada. Vacío: no hay.
    #[serde(default)]
    oncall_number: Option<String>,
    /// A quien llama y nadie atiende le sale un mensaje de texto. Sin decirlo, se queda como está:
    /// una página antigua no lo enciende ni lo apaga sin querer.
    #[serde(default)]
    missed_call_text: Option<bool>,
}

impl PhoneSettings {
    fn new(
        week: Week,
        menu: bool,
        record: bool,
        modules: BTreeSet<Module>,
        fax_email: Option<String>,
        voicemail_email: Option<String>,
        report_email: Option<String>,
    ) -> Self {
        Self {
            days: (1..)
                .zip(week.days)
                .filter_map(|(weekday, shift)| {
                    shift.map(|shift| OpenDay {
                        weekday,
                        opens: shift.opens,
                        closes: shift.closes,
                    })
                })
                .collect(),
            closed_days: week.closed,
            menu,
            record,
            modules,
            fax_email,
            fax_attach: true,
            voicemail_email,
            report_email,
            forward_unanswered_to: None,
            forward_closed_to: None,
            oncall_number: None,
            missed_call_text: Some(true),
        }
    }

    /// Qué cambia de unos ajustes a otros.
    fn changes_to(&self, next: &Self) -> Vec<Changed> {
        let mut changed = Vec::new();
        if self.record != next.record {
            changed.push(if next.record {
                Changed::RecordOn
            } else {
                Changed::RecordOff
            });
        }
        if self.menu != next.menu {
            changed.push(if next.menu {
                Changed::MenuOn
            } else {
                Changed::MenuOff
            });
        }
        if self.days != next.days {
            changed.push(Changed::Hours);
        }
        if self.closed_days != next.closed_days {
            changed.push(Changed::ClosedDays);
        }
        let (on, off) = modules::switched(&self.modules, &next.modules);
        changed.extend(on.into_iter().map(|module| match module {
            Module::Fax => Changed::FaxOn,
            Module::Texting => Changed::TextingOn,
            Module::Appointments => Changed::AppointmentsOn,
        }));
        changed.extend(off.into_iter().map(|module| match module {
            Module::Fax => Changed::FaxOff,
            Module::Texting => Changed::TextingOff,
            Module::Appointments => Changed::AppointmentsOff,
        }));
        if self.fax_email != next.fax_email {
            changed.push(Changed::FaxEmail);
        }
        if self.fax_attach != next.fax_attach {
            changed.push(if next.fax_attach {
                Changed::FaxAttachOn
            } else {
                Changed::FaxAttachOff
            });
        }
        if self.voicemail_email != next.voicemail_email {
            changed.push(Changed::VoicemailEmail);
        }
        if self.report_email != next.report_email {
            changed.push(Changed::ReportEmail);
        }
        if (self.forward_unanswered_to, self.forward_closed_to)
            != (next.forward_unanswered_to, next.forward_closed_to)
        {
            changed.push(Changed::Forwarding);
        }
        if self.oncall_number != next.oncall_number {
            changed.push(Changed::OnCall);
        }
        if self.missed_call_text != next.missed_call_text {
            changed.push(if next.missed_call_text == Some(true) {
                Changed::MissedCallTextOn
            } else {
                Changed::MissedCallTextOff
            });
        }
        changed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Changed {
    /// La clínica se acaba de dar de alta.
    Created,
    /// Quien administra el servicio cambió sus números de teléfono.
    Numbers,
    RecordOn,
    RecordOff,
    MenuOn,
    MenuOff,
    Hours,
    ClosedDays,
    TextingOn,
    TextingOff,
    FaxOn,
    FaxOff,
    AppointmentsOn,
    AppointmentsOff,
    /// A quién se avisa de los faxes.
    FaxEmail,
    /// Si el aviso de un fax lleva el documento adjunto.
    FaxAttachOn,
    FaxAttachOff,
    /// A quién se avisa de los mensajes de voz.
    VoicemailEmail,
    /// A quién se envía el informe semanal.
    ReportEmail,
    /// A qué otra clínica se desvían las llamadas.
    Forwarding,
    /// El teléfono de guardia.
    OnCall,
    /// El mensaje automático tras una llamada perdida.
    MissedCallTextOn,
    MissedCallTextOff,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ForwardOption {
    id: Uuid,
    name: String,
}

/// A qué otra clínica se desvían sus llamadas: si nadie contesta y si está cerrada.
async fn forwards(
    connection: &mut PgConnection,
    id: Uuid,
) -> sqlx::Result<(Option<Uuid>, Option<Uuid>)> {
    sqlx::query_as("SELECT forward_unanswered_to, forward_closed_to FROM locations WHERE id = $1")
        .bind(id)
        .fetch_one(connection)
        .await
}

/// Si el aviso de un fax lleva el documento, el teléfono de guardia y si sale el mensaje automático.
async fn extras(
    connection: &mut PgConnection,
    id: Uuid,
) -> sqlx::Result<(bool, Option<String>, Option<bool>)> {
    sqlx::query_as(
        "SELECT fax_attach, oncall_number, missed_call_text FROM locations WHERE id = $1",
    )
    .bind(id)
    .fetch_one(connection)
    .await
}

/// Las otras clínicas de la misma empresa que tienen número en la centralita.
async fn forward_options(
    connection: &mut PgConnection,
    organization_id: Uuid,
    id: Uuid,
) -> sqlx::Result<Vec<ForwardOption>> {
    sqlx::query_as(
        "SELECT l.id, l.name FROM locations l
         WHERE l.organization_id = $1 AND l.id <> $2
           AND EXISTS (SELECT 1 FROM phone_lines p WHERE p.location_id = l.id)
         ORDER BY l.id",
    )
    .bind(organization_id)
    .bind(id)
    .fetch_all(connection)
    .await
}

#[derive(Serialize, ToSchema)]
pub struct Clinic {
    id: Uuid,
    location: String,
    /// Vacío: esta clínica todavía no tiene un número en la centralita.
    number: Option<String>,
    /// El fax de la clínica, si tiene.
    fax_number: Option<String>,
    /// Desde qué número escribe la clínica, si tiene.
    sms_number: Option<String>,
    /// Sin la aprobación de las operadoras, la clínica recibe mensajes pero no los envía.
    sms_registration: SmsRegistration,
    open_now: bool,
    /// Cuándo vuelve a abrir, si está cerrada.
    opens_at: Option<DateTime<Utc>>,
    /// Esta persona puede encender y apagar partes de la aplicación, y decidir los desvíos.
    can_set_modules: bool,
    /// Las otras clínicas de la red en las que puede sonar una llamada desviada.
    forward_options: Vec<ForwardOption>,
    #[serde(flatten)]
    settings: PhoneSettings,
}

#[utoipa::path(get, path = "/api/clinics", responses(
    (status = OK, body = Vec<Clinic>),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
))]
pub async fn clinics(
    State(pool): State<PgPool>,
    user: CurrentUser,
) -> Result<Json<Vec<Clinic>>, AppError> {
    let scope = user.scope(Permission::ManageClinic)?;
    let mut connection = pool.acquire().await?;
    let now = clock::now(&mut connection).await?;
    type Row = (
        Uuid,
        Uuid,
        String,
        bool,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        SmsRegistration,
        Option<String>,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT l.id, l.organization_id, l.name, l.phone_menu, l.record_calls,
                (SELECT min(number) FROM phone_lines WHERE location_id = l.id),
                l.fax_number, l.fax_email, l.sms_number, l.sms_registration, l.voicemail_email, l.report_email
         FROM locations l
         WHERE EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS s (organization_id, location_id)
             WHERE s.organization_id = l.organization_id
               AND (s.location_id IS NULL OR s.location_id = l.id))
         ORDER BY l.organization_id, l.id",
    )
    .bind(scope.organizations)
    .bind(scope.locations)
    .fetch_all(&mut *connection)
    .await?;
    let mut clinics = Vec::with_capacity(rows.len());
    for row in rows {
        let (
            id,
            organization_id,
            location,
            menu,
            record,
            number,
            fax_number,
            fax_email,
            sms_number,
            sms_registration,
            voicemail_email,
            report_email,
        ) = row;
        let week = hours::load(&mut connection, id).await?;
        let modules = modules::load(&mut connection, id).await?;
        let opens_at = week.next_open(now);
        let mut settings = PhoneSettings::new(
            week,
            menu,
            record,
            modules,
            fax_email,
            voicemail_email,
            report_email,
        );
        (settings.forward_unanswered_to, settings.forward_closed_to) =
            forwards(&mut connection, id).await?;
        (
            settings.fax_attach,
            settings.oncall_number,
            settings.missed_call_text,
        ) = extras(&mut connection, id).await?;
        clinics.push(Clinic {
            id,
            location,
            number,
            fax_number,
            sms_number,
            sms_registration,
            open_now: opens_at == Some(now),
            opens_at: opens_at.filter(|at| *at != now),
            can_set_modules: !user
                .roles_with(Permission::ManageModules, organization_id, id)
                .is_empty(),
            forward_options: forward_options(&mut connection, organization_id, id).await?,
            settings,
        });
    }
    Ok(Json(clinics))
}

/// Anota en la clínica algo que no cambia sus ajustes, como sus números: quién y cuándo.
pub(crate) async fn note(
    tx: &mut PgConnection,
    organization_id: Uuid,
    id: Uuid,
    user_id: Uuid,
    changed: Changed,
) -> Result<(), AppError> {
    let (menu, record, fax_email, voicemail_email, report_email): (
        bool,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT phone_menu, record_calls, fax_email, voicemail_email, report_email
         FROM locations WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let mut now = PhoneSettings::new(
        hours::load(&mut *tx, id).await?,
        menu,
        record,
        modules::load(&mut *tx, id).await?,
        fax_email,
        voicemail_email,
        report_email,
    );
    (now.forward_unanswered_to, now.forward_closed_to) = forwards(&mut *tx, id).await?;
    (now.fax_attach, now.oncall_number, now.missed_call_text) = extras(&mut *tx, id).await?;
    sqlx::query(
        "INSERT INTO settings_changes (organization_id, location_id, user_id, at, before, after, changed)
         VALUES ($1, $2, $3, $4, $5, $5, $6)",
    )
    .bind(organization_id)
    .bind(id)
    .bind(user_id)
    .bind(clock::now(&mut *tx).await?)
    .bind(sqlx::types::Json(&now))
    .bind(sqlx::types::Json([changed]))
    .execute(&mut *tx)
    .await?;
    Ok(())
}

#[derive(Deserialize, ToSchema)]
pub struct NewClinic {
    organization_id: Uuid,
    #[schema(min_length = 1, max_length = 80)]
    name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Created {
    id: Uuid,
}

/// Da de alta una clínica en la empresa. Empieza sin horario, sin números y con todo apagado:
/// los números los pone quien administra el servidor cuando la operadora los entrega.
#[utoipa::path(post, path = "/api/clinics", request_body = NewClinic, responses(
    (status = OK, body = Created),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn add_clinic(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Json(body): Json<NewClinic>,
) -> Result<Json<Created>, AppError> {
    // Solo la dirección de toda la empresa: quien dirige una sola clínica no crea otras.
    let directs = user.grants.iter().any(|grant| {
        grant.organization_id == body.organization_id
            && grant.location_id.is_none()
            && grant.allows(Permission::ManageModules)
    });
    if !directs {
        return Err(AppError::Forbidden);
    }
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(AppError::Invalid("el nombre va de 1 a 80 caracteres"));
    }
    let mut tx = pool.begin().await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO locations (id, organization_id, name) VALUES (gen_random_uuid(), $1, $2)
         ON CONFLICT (organization_id, name) DO NOTHING RETURNING id",
    )
    .bind(body.organization_id)
    .bind(name)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or(AppError::Invalid("ya hay una clínica con ese nombre"))?;
    let empty = PhoneSettings::new(
        hours::load(&mut tx, id).await?,
        false,
        false,
        BTreeSet::new(),
        None,
        None,
        None,
    );
    sqlx::query(
        "INSERT INTO settings_changes (organization_id, location_id, user_id, at, before, after, changed)
         VALUES ($1, $2, $3, $4, $5, $5, $6)",
    )
    .bind(body.organization_id)
    .bind(id)
    .bind(user.id)
    .bind(clock::now(&mut tx).await?)
    .bind(sqlx::types::Json(&empty))
    .bind(sqlx::types::Json([Changed::Created]))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Created { id }))
}

/// El correo de un aviso, sin espacios alrededor. Vacío: no se avisa a nadie.
fn notice_address(text: Option<String>) -> Result<Option<String>, AppError> {
    match text.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => mail::address(text)
            .map(|address| Some(address.to_owned()))
            .ok_or(AppError::Invalid("el correo de aviso no es válido")),
    }
}

#[utoipa::path(put, path = "/api/clinics/{id}", params(("id" = Uuid, Path)),
    request_body = PhoneSettings, responses(
    (status = NO_CONTENT),
    (status = UNAUTHORIZED, body = ErrorBody),
    (status = FORBIDDEN, body = ErrorBody),
    (status = NOT_FOUND, body = ErrorBody),
    (status = UNPROCESSABLE_ENTITY, body = ErrorBody),
))]
pub async fn set_clinic(
    State(pool): State<PgPool>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(mut settings): Json<PhoneSettings>,
) -> Result<StatusCode, AppError> {
    user.scope(Permission::ManageClinic)?;
    settings.days.sort_by_key(|day| day.weekday);
    let days = &settings.days;
    let weekdays: BTreeSet<i16> = days.iter().map(|day| day.weekday).collect();
    if weekdays.len() != days.len() || !weekdays.iter().all(|day| (1..=7).contains(day)) {
        return Err(AppError::Invalid("cada día de la semana va una sola vez"));
    }
    if days.iter().any(|day| day.opens >= day.closes) {
        return Err(AppError::Invalid(
            "la hora de cierre va después de la de apertura",
        ));
    }
    if settings.closed_days.len() > MAX_CLOSED_DAYS {
        return Err(AppError::Invalid("hay demasiados días cerrados"));
    }
    settings.fax_email = notice_address(settings.fax_email.take())?;
    settings.voicemail_email = notice_address(settings.voicemail_email.take())?;
    settings.report_email = notice_address(settings.report_email.take())?;
    settings.oncall_number = match settings.oncall_number.take().as_deref().map(str::trim) {
        None | Some("") => None,
        Some(number) if numbers::is_number(number) => Some(number.to_owned()),
        Some(_) => {
            return Err(AppError::Invalid(
                "el teléfono de guardia va con el prefijo del país: +1 y diez cifras",
            ));
        }
    };

    let mut tx = pool.begin().await?;
    let (organization_id, menu, record, fax_email, voicemail_email, report_email): (
        Uuid,
        bool,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT organization_id, phone_menu, record_calls, fax_email, voicemail_email, report_email
         FROM locations WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    if user
        .roles_with(Permission::ManageClinic, organization_id, id)
        .is_empty()
    {
        return Err(AppError::NotFound);
    }
    let mut before = PhoneSettings::new(
        hours::load(&mut tx, id).await?,
        menu,
        record,
        modules::load(&mut tx, id).await?,
        fax_email,
        voicemail_email,
        report_email,
    );
    (before.forward_unanswered_to, before.forward_closed_to) = forwards(&mut tx, id).await?;
    (
        before.fax_attach,
        before.oncall_number,
        before.missed_call_text,
    ) = extras(&mut tx, id).await?;
    settings.missed_call_text = settings.missed_call_text.or(before.missed_call_text);
    let next_forwards = (settings.forward_unanswered_to, settings.forward_closed_to);
    let forwards_change = (before.forward_unanswered_to, before.forward_closed_to) != next_forwards
        || before.oncall_number != settings.oncall_number;
    // Que suenen los teléfonos de otra clínica lo decide dirección.
    if (before.modules != settings.modules || forwards_change)
        && user
            .roles_with(Permission::ManageModules, organization_id, id)
            .is_empty()
    {
        return Err(AppError::Forbidden);
    }
    if forwards_change {
        let options = forward_options(&mut tx, organization_id, id).await?;
        let allowed = |target: Option<Uuid>| {
            target.is_none_or(|target| options.iter().any(|option| option.id == target))
        };
        if !allowed(next_forwards.0) || !allowed(next_forwards.1) {
            return Err(AppError::Invalid("no se puede desviar a esa clínica"));
        }
    }
    // Guardar sin cambiar nada no es un cambio.
    let changed = before.changes_to(&settings);
    if changed.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }
    sqlx::query(
        "INSERT INTO settings_changes (organization_id, location_id, user_id, at, before, after, changed)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(organization_id)
    .bind(id)
    .bind(user.id)
    .bind(clock::now(&mut tx).await?)
    .bind(sqlx::types::Json(&before))
    .bind(sqlx::types::Json(&settings))
    .bind(sqlx::types::Json(&changed))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE locations SET phone_menu = $2, record_calls = $3, fax_email = $4, voicemail_email = $5,
                report_email = $6
         WHERE id = $1",
    )
    .bind(id)
    .bind(settings.menu)
    .bind(settings.record)
    .bind(&settings.fax_email)
    .bind(&settings.voicemail_email)
    .bind(&settings.report_email)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE locations SET forward_unanswered_to = $2, forward_closed_to = $3, fax_attach = $4,
                oncall_number = $5, missed_call_text = $6,
                -- Al encenderlo no se escribe a quien llamó mientras estaba apagado.
                missed_call_text_since = CASE WHEN $6 AND NOT missed_call_text THEN now()
                                              ELSE missed_call_text_since END
         WHERE id = $1",
    )
    .bind(id)
    .bind(settings.forward_unanswered_to)
    .bind(settings.forward_closed_to)
    .bind(settings.fax_attach)
    .bind(&settings.oncall_number)
    .bind(settings.missed_call_text)
    .execute(&mut *tx)
    .await?;
    modules::save(&mut tx, id, &settings.modules).await?;
    if before.report_email.is_none() && settings.report_email.is_some() {
        reports::start_from_now(&mut tx, id).await?;
    }
    for table in ["opening_hours", "closed_days"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE location_id = $1"
        )))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    for day in days {
        sqlx::query(
            "INSERT INTO opening_hours (location_id, weekday, opens, closes) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(day.weekday)
        .bind(day.opens)
        .bind(day.closes)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("INSERT INTO closed_days (location_id, day) SELECT $1, unnest($2::date[])")
        .bind(id)
        .bind(settings.closed_days.into_iter().collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
