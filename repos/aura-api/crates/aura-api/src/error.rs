//! [`ApiError`]: every way a request fails, and the JSON it answers with.
//!
//! The body has aura-gateway's shape, `{"error":{"code","message"}}`, so
//! clients read both the same way. A database or gateway failure answers
//! with a generic message; the cause is logged here, once, with no secret
//! in it (aura-db's errors never carry the URL's user or password).

use crate::auth::AuthError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// A request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// The caller isn't signed in, or the sign-in couldn't be checked.
    #[error(transparent)]
    Auth(#[from] AuthError),
    /// What was asked for doesn't exist.
    #[error("{0}")]
    NotFound(&'static str),
    /// The database failed or didn't answer.
    #[error(transparent)]
    Database(#[from] aura_db::DbError),
}

impl ApiError {
    /// The status, the stable code clients match on, and the message.
    fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::Auth(AuthError::Missing | AuthError::Refused) => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "sign in to Aura and send the token as a Bearer header".to_string(),
            ),
            Self::Auth(AuthError::Unavailable(_)) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "AUTH_UNAVAILABLE",
                "the sign-in could not be checked; try again".to_string(),
            ),
            Self::NotFound(what) => (StatusCode::NOT_FOUND, "NOT_FOUND", (*what).to_string()),
            Self::Database(aura_db::DbError::Timeout { .. } | aura_db::DbError::Connect { .. }) => {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "DATABASE_UNAVAILABLE",
                    "the database is not answering; try again".to_string(),
                )
            }
            Self::Database(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "the database request failed".to_string(),
            ),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = self.parts();
        match &self {
            Self::Auth(AuthError::Unavailable(_)) => {
                tracing::warn!(error = %self, "sign-in check failed");
            }
            Self::Database(_) => tracing::error!(error = %self, "database request failed"),
            Self::Auth(_) | Self::NotFound(_) => {}
        }
        let body = json!({ "error": { "code": code, "message": message } });
        (status, Json(body)).into_response()
    }
}
