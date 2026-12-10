//! `PUT`, `GET` and `DELETE /v1/uploads/{upload_id}/{name}`: the signed-in
//! caller's uploads, kept in the private Blob store under their own owner
//! key ([`crate::uploads::key`]).
//!
//! The caller is checked first, so a request without a sign-in gets 401
//! whatever else is wrong with it. A body is never read unbounded: a
//! `Content-Length` over the type's limit is refused before reading, and
//! the read stops at the limit. Logs carry the upload id and size only.

use crate::auth::Caller;
use crate::blob::{BlobStore, Overwrite};
use crate::error::ApiError;
use crate::state::AppState;
use crate::uploads::{key, FileName, UploadError, UploadId, UploadType};
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;
use std::sync::Arc;

/// What a stored upload answers with.
#[derive(Debug, Serialize)]
struct Stored {
    upload_id: String,
    name: String,
    bytes: usize,
    content_type: &'static str,
}

/// Keep the body as the caller's upload `upload_id`/`name`.
pub(super) async fn put(
    State(state): State<AppState>,
    caller: Caller,
    path: Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_path(path)?;
    let store = store(&state)?;
    let kind = UploadType::parse(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
    )?;
    let bytes = read_body(&headers, body, kind, state.file_limit).await?;
    kind.check(&bytes)?;
    let size = bytes.len();
    store
        .put(&key(&caller.user, &id, &name), bytes, Overwrite::Never)
        .await?;
    tracing::info!(upload_id = %id, bytes = size, "upload stored");
    let stored = Stored {
        upload_id: id.to_string(),
        name: name.as_str().to_string(),
        bytes: size,
        content_type: kind.as_str(),
    };
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(stored),
    ))
}

/// The caller's upload `upload_id`/`name`, as opaque bytes.
pub(super) async fn get(
    State(state): State<AppState>,
    caller: Caller,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_path(path)?;
    let store = store(&state)?;
    let bytes = store
        .get(&key(&caller.user, &id, &name), state.file_limit)
        .await?
        .ok_or(ApiError::NotFound("no such upload"))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_DISPOSITION, "attachment"),
        ],
        bytes,
    ))
}

/// Delete the caller's upload `upload_id`/`name`: 204 whether or not it
/// was there, so a retry after a lost answer is safe. Only the caller's
/// own key is ever named ([`key`]), so another user's upload with the
/// same id and name is untouched.
pub(super) async fn delete(
    State(state): State<AppState>,
    caller: Caller,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_path(path)?;
    let store = store(&state)?;
    store.delete(&[key(&caller.user, &id, &name)]).await?;
    tracing::info!(upload_id = %id, "upload deleted");
    Ok((
        StatusCode::NO_CONTENT,
        [(header::CACHE_CONTROL, "no-store")],
    ))
}

/// The upload id and file name of the path.
fn parse_path(
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(UploadId, FileName), UploadError> {
    let Path((id, name)) = path.map_err(|_| UploadError::BadPath)?;
    Ok((UploadId::parse(&id)?, FileName::parse(&name)?))
}

/// The Blob store, or 503 when none is configured.
fn store(state: &AppState) -> Result<Arc<BlobStore>, ApiError> {
    state
        .uploads
        .as_ref()
        .map(Arc::clone)
        .ok_or(ApiError::UploadsUnavailable)
}

/// The body, at most `kind`'s limit (a file's being `file_limit`) and
/// not empty.
async fn read_body(
    headers: &HeaderMap,
    body: Body,
    kind: UploadType,
    file_limit: usize,
) -> Result<Vec<u8>, UploadError> {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let limit = kind.limit(file_limit);
    if declared.is_some_and(|len| usize::try_from(len).map_or(true, |len| len > limit)) {
        return Err(kind.too_large(file_limit));
    }
    // Past a `Content-Length` within the limit, a failed read is a broken
    // body; without one, it is the limit reached.
    let bytes = axum::body::to_bytes(body, limit).await.map_err(|_| {
        if declared.is_some() {
            UploadError::Unreadable
        } else {
            kind.too_large(file_limit)
        }
    })?;
    if bytes.is_empty() {
        return Err(UploadError::Empty);
    }
    Ok(bytes.to_vec())
}
