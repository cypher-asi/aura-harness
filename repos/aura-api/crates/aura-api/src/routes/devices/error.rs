//! [`RelayError`]: how a device relay request fails, in the same JSON
//! shape as [`ApiError`].

use crate::auth::AuthError;
use crate::error::ApiError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// A relay request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    /// Sign-in, a missing account or the database: as everywhere else.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// The request is malformed: a bad id, or a body that isn't a JSON
    /// object.
    #[error("{0}")]
    Invalid(&'static str),
    /// The body is over the route's limit.
    #[error("the body is over {limit} bytes")]
    TooLarge { limit: usize },
    /// The device already has as many commands waiting as it may.
    #[error("too many commands are waiting for this device")]
    TooManyCommands,
}

impl From<aura_db::DbError> for RelayError {
    fn from(error: aura_db::DbError) -> Self {
        Self::Api(error.into())
    }
}

impl From<AuthError> for RelayError {
    fn from(error: AuthError) -> Self {
        Self::Api(error.into())
    }
}

impl IntoResponse for RelayError {
    fn into_response(self) -> Response {
        let message = self.to_string();
        let (status, code) = match self {
            Self::Api(error) => return error.into_response(),
            Self::Invalid(_) => (StatusCode::BAD_REQUEST, "INVALID_REQUEST"),
            Self::TooLarge { .. } => (StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE"),
            Self::TooManyCommands => (StatusCode::TOO_MANY_REQUESTS, "TOO_MANY_COMMANDS"),
        };
        let body = json!({ "error": { "code": code, "message": message } });
        (status, Json(body)).into_response()
    }
}
