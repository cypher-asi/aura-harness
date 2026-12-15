//! [`NotesError`]: how a notes request fails, in the same JSON shape as
//! [`ApiError`].

use crate::auth::AuthError;
use crate::blob::BlobError;
use crate::error::ApiError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// A notes request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum NotesError {
    /// Sign-in, the database or Blob: as everywhere else.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// The request is malformed: an id, a name, a path, a hash or a body.
    #[error("{0}")]
    Invalid(String),
    /// The body is over the limit.
    #[error("the body is over {limit} bytes")]
    TooLarge { limit: usize },
    /// The bytes sent don't hash to the object's name.
    #[error("the body's SHA-256 is not the one in the path")]
    HashMismatch,
    /// Keeping the object would take the user past their quota.
    #[error("keeping it would pass the {quota} bytes each user may keep")]
    QuotaExceeded { quota: u64 },
    /// No Blob store is configured, so contents can't be kept.
    #[error("notes contents are not configured on this server")]
    Unavailable,
}

impl NotesError {
    /// [`Self::Invalid`] for `why`.
    pub(super) fn invalid(why: impl Into<String>) -> Self {
        Self::Invalid(why.into())
    }
}

impl From<aura_db::DbError> for NotesError {
    fn from(error: aura_db::DbError) -> Self {
        Self::Api(error.into())
    }
}

impl From<AuthError> for NotesError {
    fn from(error: AuthError) -> Self {
        Self::Api(error.into())
    }
}

impl From<BlobError> for NotesError {
    fn from(error: BlobError) -> Self {
        Self::Api(error.into())
    }
}

impl IntoResponse for NotesError {
    fn into_response(self) -> Response {
        let message = self.to_string();
        let (status, code) = match self {
            Self::Api(error) => return error.into_response(),
            Self::Invalid(_) => (StatusCode::BAD_REQUEST, "INVALID_REQUEST"),
            Self::TooLarge { .. } => (StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE"),
            Self::HashMismatch => (StatusCode::BAD_REQUEST, "HASH_MISMATCH"),
            Self::QuotaExceeded { .. } => (StatusCode::PAYLOAD_TOO_LARGE, "QUOTA_EXCEEDED"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "NOTES_UNAVAILABLE"),
        };
        let body = json!({ "error": { "code": code, "message": message } });
        (status, Json(body)).into_response()
    }
}
