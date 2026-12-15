use std::fmt;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug)]
pub enum ApiError {
    /// An error that is safe to expose to the client as `{"detail": ...}`.
    Status(StatusCode, String),
    Internal(anyhow::Error),
    Sqlx(sqlx::Error),
    Json(serde_json::Error),
}

impl ApiError {
    pub fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        Self::Status(status, detail.into())
    }

    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, detail)
    }

    pub fn unauthorized(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, detail)
    }

    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, detail)
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, detail)
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, detail)
    }

    pub fn validation(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, detail)
    }

    pub fn bad_gateway(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, detail)
    }

    pub fn server(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, detail)
    }

    /// Status and message used when logging usage rows.
    pub fn status_code(&self) -> u16 {
        match self {
            ApiError::Status(status, _) => status.as_u16(),
            _ => 500,
        }
    }

    /// Human readable detail for cases where the old code surfaced
    /// `HTTPException.detail` (for example the per-account usage snapshot).
    pub fn detail(&self) -> String {
        match self {
            ApiError::Status(_, detail) => detail.clone(),
            other => {
                tracing::error!(error = %other, "internal error mapped to generic detail");
                "Internal Server Error".to_string()
            }
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Status(status, detail) => write!(f, "{status}: {detail}"),
            ApiError::Internal(err) => write!(f, "internal error: {err:#}"),
            ApiError::Sqlx(err) => write!(f, "database error: {err}"),
            ApiError::Json(err) => write!(f, "json error: {err}"),
        }
    }
}

impl std::error::Error for ApiError {}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::Status(status, detail) => {
                (status, Json(json!({ "detail": detail }))).into_response()
            }
            other => {
                // Database, JSON and unexpected failures are logged with full
                // context but never exposed to the client.
                tracing::error!(error = %other, "unhandled request error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "detail": "Internal Server Error" })),
                )
                    .into_response()
            }
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        ApiError::Sqlx(err)
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        ApiError::Internal(err)
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(err: serde_json::Error) -> Self {
        ApiError::Json(err)
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
