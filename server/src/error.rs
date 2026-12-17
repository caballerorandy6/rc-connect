use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    clock,
    monitoring::{self, Fault},
    tasks::Refusal,
};

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: String,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("hay que iniciar sesión")]
    Unauthorized,
    #[error("correo o contraseña incorrectos")]
    BadCredentials,
    #[error("demasiados intentos; espera 15 minutos")]
    TooManyAttempts,
    #[error("tu rol no permite ver esto")]
    Forbidden,
    /// También cuando existe pero es de otra sede o empresa: no se confirma su existencia.
    #[error("no encontrado")]
    NotFound,
    #[error("{0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    InvalidStep(#[from] clock::InvalidStep),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::Unauthorized | Self::BadCredentials => StatusCode::UNAUTHORIZED,
            Self::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Refused(Refusal::Taken | Refusal::NotYours | Refusal::Closed) => {
                StatusCode::CONFLICT
            }
            Self::Refused(Refusal::BadDate | Refusal::BadText)
            | Self::Invalid(_)
            | Self::InvalidStep(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Database(_) | Self::Other(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let fault = match &self {
            Self::Database(error) => Some(monitoring::name_of_database(error)),
            Self::Other(error) => Some(monitoring::name_of(error)),
            _ => None,
        };
        // El detalle queda en el registro, no en la respuesta.
        let error = if status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(error = ?self, "error interno");
            "error interno".into()
        } else {
            self.to_string()
        };
        let mut response = (status, Json(ErrorBody { error })).into_response();
        if let Some(fault) = fault {
            response.extensions_mut().insert(Fault(fault));
        }
        response
    }
}
