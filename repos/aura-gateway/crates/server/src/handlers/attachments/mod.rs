//! Chat attachments on the gateway's private Vercel Blob store.
//!
//! `PUT /v1/attachments/:upload_id/:name?kind=image|file` stores the body;
//! `GET /v1/attachments/:upload_id/:name` reads it back. Both need a user
//! JWT. The desktop app never holds the store's token: it lives only in
//! this server's `BLOB_READ_WRITE_TOKEN`.
//!
//! # Invariants
//!
//! * Objects are keyed `attachments/<user hash>/<upload id>/<name>`, the
//!   user hash being the first 32 hex digits of SHA-256 of the JWT's user
//!   id, so a user reads only what they stored.
//! * A PUT never replaces an object (`409 ALREADY_EXISTS`).
//! * Images are at most 3.75 MiB, PNG, JPEG, GIF or WebP by both
//!   `Content-Type` and their first bytes; files at most 10 MiB.
//! * Nothing here logs or answers with the token, the JWT or a body
//!   Vercel sent; errors carry Vercel's status and error code at most.

mod validate;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use aura_gateway_auth::AuthUser;
use aura_gateway_proxy::blob::{BlobError, BlobStore};

use crate::state::AppState;
use validate::Kind;
pub use validate::FILE_MAX_BYTES;
#[cfg(test)]
use validate::IMAGE_MAX_BYTES;

/// Body limit of the attachment routes: the largest file, plus room for
/// the request to be refused with a clear 413 by [`validate::content`]
/// rather than cut off.
pub const BODY_LIMIT: usize = FILE_MAX_BYTES + 1024;

/// An attachment endpoint's refusal, as the gateway's JSON error body.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub(crate) fn bad_request(message: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "BAD_REQUEST", message)
    }

    pub(crate) fn unsupported(message: &str) -> Self {
        Self::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
            message,
        )
    }

    pub(crate) fn too_large(kind: Kind) -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE",
            format!(
                "An {} attachment may be at most {} bytes",
                kind.as_str(),
                kind.max_bytes()
            ),
        )
    }

    fn not_configured() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "BLOB_NOT_CONFIGURED",
            "Attachment storage is not configured on this server (BLOB_READ_WRITE_TOKEN)",
        )
    }

    fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", "No such attachment")
    }

    fn storage(error: &BlobError) -> Self {
        match error {
            BlobError::AlreadyExists => Self::new(
                StatusCode::CONFLICT,
                "ALREADY_EXISTS",
                "An attachment is already stored under this upload id and name",
            ),
            BlobError::InvalidKey => Self::bad_request("Invalid attachment path"),
            _ => Self::new(StatusCode::BAD_GATEWAY, "STORAGE_ERROR", error.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = serde_json::json!({
            "error": { "code": self.code, "message": self.message }
        });
        (self.status, Json(body)).into_response()
    }
}

/// `?kind=` of a PUT.
#[derive(Debug, Deserialize)]
pub struct PutQuery {
    kind: Option<String>,
}

/// PUT /v1/attachments/:upload_id/:name?kind=image|file
///
/// Stores the body in the private Blob store for the signed-in user and
/// answers `201 {"pathname", "bytes"}` (`pathname` is relative to the
/// user's folder).
pub async fn put_attachment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((upload_id, name)): Path<(String, String)>,
    Query(query): Query<PutQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let blob = admit(&state, &auth)?;
    validate::upload_id(&upload_id)?;
    validate::name(&name)?;
    let kind = Kind::parse(query.kind.as_deref())?;
    let media_type = validate::media_type(&headers)?;
    validate::content(kind, &media_type, &body)?;
    let bytes = body.len();
    let key = object_key(&auth.user_id, &upload_id, &name);
    blob.put(&key, body).await.map_err(|error| {
        tracing::warn!(%upload_id, %error, "Attachment not stored");
        ApiError::storage(&error)
    })?;
    tracing::info!(%upload_id, kind = kind.as_str(), bytes, "Stored attachment");
    let receipt = serde_json::json!({ "pathname": format!("{upload_id}/{name}"), "bytes": bytes });
    Ok((StatusCode::CREATED, Json(receipt)).into_response())
}

/// GET /v1/attachments/:upload_id/:name
///
/// The signed-in user's attachment, as `application/octet-stream`.
pub async fn get_attachment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((upload_id, name)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let blob = admit(&state, &auth)?;
    validate::upload_id(&upload_id)?;
    validate::name(&name)?;
    let key = object_key(&auth.user_id, &upload_id, &name);
    let max = u64::try_from(FILE_MAX_BYTES).unwrap_or(u64::MAX);
    let bytes = blob.get(&key, max).await.map_err(|error| {
        tracing::warn!(%upload_id, %error, "Attachment not read");
        ApiError::storage(&error)
    })?;
    let bytes = bytes.ok_or_else(ApiError::not_found)?;
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (header::CACHE_CONTROL, "private, no-store"),
    ];
    Ok((StatusCode::OK, headers, bytes).into_response())
}

/// The Blob store, once the user is within the attachment rate limit and
/// the server has a store.
fn admit<'a>(state: &'a AppState, auth: &AuthUser) -> Result<&'a BlobStore, ApiError> {
    if let Err(retry_after) = state.attachments.limiter.check(&auth.user_id) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            format!("Too many attachment requests; retry in {retry_after} s"),
        ));
    }
    state
        .attachments
        .blob
        .as_deref()
        .ok_or_else(ApiError::not_configured)
}

/// `attachments/<user hash>/<upload id>/<name>`.
fn object_key(user_id: &str, upload_id: &str, name: &str) -> String {
    format!("attachments/{}/{upload_id}/{name}", user_folder(user_id))
}

/// The first 32 hex digits of SHA-256 of `user_id`: one folder per user,
/// without the id itself in the store.
fn user_folder(user_id: &str) -> String {
    Sha256::digest(user_id.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests;
