//! [`ApiError`]: every way a request fails, and the JSON it answers with.
//!
//! The body has aura-gateway's shape, `{"error":{"code","message"}}`, so
//! clients read both the same way. A database, zauth or Blob failure
//! answers with a generic message; the cause is logged here, once, with no
//! secret in it (aura-db's errors never carry the URL's user or password;
//! a [`BlobError`] carries only the status and Vercel's error code).

use crate::auth::AuthError;
use crate::blob::BlobError;
use crate::hub_auth::HubAuthError;
use crate::media::MediaError;
use crate::uploads::UploadError;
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
    /// An upload that isn't accepted: its id, name, type, size or bytes.
    #[error(transparent)]
    Upload(#[from] UploadError),
    /// Media, a part of it or its manifest that isn't accepted.
    #[error(transparent)]
    Media(#[from] MediaError),
    /// No Blob store is configured (`BLOB_READ_WRITE_TOKEN`).
    #[error("uploads are not configured")]
    UploadsUnavailable,
    /// Blob failed, refused, answered wrongly or didn't answer in time.
    #[error(transparent)]
    Blob(#[from] BlobError),
    /// A hub's token, proof or grant was refused (`crate::hub_auth`).
    #[error(transparent)]
    Hub(#[from] HubAuthError),
}

/// A status, the stable code clients match on, and the message.
type Parts = (StatusCode, &'static str, String);

impl ApiError {
    fn parts(&self) -> Parts {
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
            Self::Database(error) => database_parts(error),
            Self::Upload(error) => upload_parts(error),
            Self::Media(error) => media_parts(error),
            Self::UploadsUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "UPLOADS_UNAVAILABLE",
                "uploads are not configured on this server".to_string(),
            ),
            Self::Blob(error) => blob_parts(error),
            Self::Hub(error) => hub_parts(error),
        }
    }
}

fn database_parts(error: &aura_db::DbError) -> Parts {
    match error {
        aura_db::DbError::Timeout { .. } | aura_db::DbError::Connect { .. } => (
            StatusCode::SERVICE_UNAVAILABLE,
            "DATABASE_UNAVAILABLE",
            "the database is not answering; try again".to_string(),
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "DATABASE_ERROR",
            "the database request failed".to_string(),
        ),
    }
}

/// The message says what is wrong with the upload: it holds nothing
/// secret, only the rule broken.
fn upload_parts(error: &UploadError) -> Parts {
    let (status, code) = match error {
        UploadError::BadId
        | UploadError::BadName(_)
        | UploadError::BadPart
        | UploadError::BadManifest(_)
        | UploadError::BadPath
        | UploadError::Empty
        | UploadError::Unreadable => (StatusCode::BAD_REQUEST, "INVALID_UPLOAD"),
        UploadError::UnsupportedType | UploadError::NotThatImage(_) => {
            (StatusCode::UNSUPPORTED_MEDIA_TYPE, "UNSUPPORTED_MEDIA_TYPE")
        }
        UploadError::Complete => (StatusCode::CONFLICT, "UPLOAD_COMPLETE"),
        UploadError::TooLarge { .. } => (StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE"),
    };
    (status, code, error.to_string())
}

/// As [`upload_parts`]: the message is the rule broken.
fn media_parts(error: &MediaError) -> Parts {
    let (status, code) = match error {
        MediaError::BadPart
        | MediaError::BadManifest(_)
        | MediaError::Empty
        | MediaError::Unreadable => (StatusCode::BAD_REQUEST, "INVALID_MEDIA"),
        MediaError::UnsupportedType => {
            (StatusCode::UNSUPPORTED_MEDIA_TYPE, "UNSUPPORTED_MEDIA_TYPE")
        }
        MediaError::TooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE"),
        MediaError::Complete => (StatusCode::CONFLICT, "MEDIA_COMPLETE"),
    };
    (status, code, error.to_string())
}

fn hub_parts(error: &HubAuthError) -> Parts {
    let (status, code) = match error {
        HubAuthError::Missing | HubAuthError::Refused => {
            (StatusCode::UNAUTHORIZED, "HUB_UNAUTHORIZED")
        }
        HubAuthError::NotLive => (StatusCode::UNAUTHORIZED, "HUB_GRANT_NOT_LIVE"),
        HubAuthError::Scope(_) => (StatusCode::FORBIDDEN, "INSUFFICIENT_SCOPE"),
        HubAuthError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "HUB_TOKENS_UNAVAILABLE"),
    };
    (status, code, error.to_string())
}

fn blob_parts(error: &BlobError) -> Parts {
    match error {
        BlobError::Timeout { .. } => (
            StatusCode::GATEWAY_TIMEOUT,
            "BLOB_TIMEOUT",
            "the upload store did not answer in time; try again".to_string(),
        ),
        _ => (
            StatusCode::BAD_GATEWAY,
            "BLOB_ERROR",
            "the upload store failed; try again".to_string(),
        ),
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
            Self::Blob(BlobError::Rejected {
                request,
                status,
                code,
            }) => {
                tracing::warn!(request, status, code = code.as_deref(), "Blob refused");
            }
            Self::Blob(_) => tracing::warn!(error = %self, "Blob request failed"),
            Self::Hub(error) => tracing::info!(%error, "hub refused"),
            Self::Auth(_)
            | Self::NotFound(_)
            | Self::Upload(_)
            | Self::Media(_)
            | Self::UploadsUnavailable => {}
        }
        let body = json!({ "error": { "code": code, "message": message } });
        (status, Json(body)).into_response()
    }
}
