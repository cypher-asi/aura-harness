//! Note contents, named by their SHA-256: which are missing, keeping
//! them, and reading them back. Their bytes live in the private Blob
//! store at [`object_key`], under the caller's own owner key.

use super::{json_body, private, tenant, NotesError};
use crate::auth::Caller;
use crate::blob::{BlobStore, Overwrite};
use crate::error::ApiError;
use crate::notes::{object_key, Sha256, MAX_ITEMS, QUOTA_BYTES};
use crate::state::AppState;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Deserialize)]
struct Hashes {
    hashes: Vec<String>,
}

/// Which of `hashes` the caller doesn't keep yet (at most 200):
/// `{"missing":[...]}`, in the order asked, each once.
pub(in crate::routes) async fn missing(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, NotesError> {
    let asked: Hashes = json_body(&body)?;
    if asked.hashes.len() > MAX_ITEMS {
        return Err(NotesError::invalid("at most 200 hashes at once"));
    }
    let mut hashes = Vec::with_capacity(asked.hashes.len());
    let mut seen = HashSet::new();
    for raw in &asked.hashes {
        let hash = Sha256::parse(raw).map_err(NotesError::invalid)?;
        if seen.insert(hash.clone()) {
            hashes.push(hash.as_str().to_string());
        }
    }
    let tenant = tenant(&state, &caller).await?;
    let stored: HashSet<String> = state
        .notes
        .stored(tenant, &hashes)
        .await?
        .into_iter()
        .collect();
    let missing: Vec<String> = hashes.into_iter().filter(|h| !stored.contains(h)).collect();
    Ok(private(
        StatusCode::OK,
        &serde_json::json!({ "missing": missing }),
    ))
}

/// Keep the body as the caller's contents `sha256`, which it must hash
/// to: 201 when stored now, 200 when it was already.
pub(in crate::routes) async fn put_object(
    State(state): State<AppState>,
    caller: Caller,
    Path(sha256): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, NotesError> {
    let hash = Sha256::parse(&sha256).map_err(NotesError::invalid)?;
    let bytes = read_body(&headers, body, state.file_limit).await?;
    if Sha256::of(&bytes) != hash {
        return Err(NotesError::HashMismatch);
    }
    let store = if bytes.is_empty() {
        None
    } else {
        Some(store(&state)?)
    };
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let tenant = tenant(&state, &caller).await?;
    if state.notes.touch(tenant, &hash, size).await? {
        return Ok(stored(StatusCode::OK, &hash, size));
    }
    let used = state.notes.bytes_used(tenant).await?;
    if used.saturating_add(size) > QUOTA_BYTES {
        return Err(NotesError::QuotaExceeded { quota: QUOTA_BYTES });
    }
    if let Some(store) = store {
        let key = object_key(&caller.user, hash.as_str());
        store.put(&key, bytes, Overwrite::Allowed).await?;
    }
    state.notes.mark_stored(tenant, &hash).await?;
    tracing::info!(bytes = size, "note contents stored");
    Ok(stored(StatusCode::CREATED, &hash, size))
}

/// The caller's contents `sha256`, as bytes, or 404.
pub(in crate::routes) async fn get_object(
    State(state): State<AppState>,
    caller: Caller,
    Path(sha256): Path<String>,
) -> Result<Response, NotesError> {
    let hash = Sha256::parse(&sha256).map_err(NotesError::invalid)?;
    let tenant = tenant(&state, &caller).await?;
    let held = state
        .notes
        .stored(tenant, &[hash.as_str().to_string()])
        .await?;
    if held.is_empty() {
        return Err(ApiError::NotFound("no such contents").into());
    }
    let bytes = if hash.is_empty_contents() {
        Vec::new()
    } else {
        let key = object_key(&caller.user, hash.as_str());
        store(&state)?
            .get(&key, state.file_limit)
            .await?
            .ok_or(ApiError::NotFound("no such contents"))?
    };
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

fn stored(status: StatusCode, hash: &Sha256, size: u64) -> Response {
    private(
        status,
        &serde_json::json!({ "sha256": hash.as_str(), "size": size }),
    )
}

/// The Blob store, or 503 when none is configured.
fn store(state: &AppState) -> Result<Arc<BlobStore>, NotesError> {
    state.uploads.clone().ok_or(NotesError::Unavailable)
}

/// The body, at most `limit` bytes: a `Content-Length` over it is refused
/// before reading, and the read stops at it.
async fn read_body(headers: &HeaderMap, body: Body, limit: usize) -> Result<Vec<u8>, NotesError> {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|len| usize::try_from(len).map_or(true, |len| len > limit)) {
        return Err(NotesError::TooLarge { limit });
    }
    // Past a `Content-Length` within the limit, a failed read is a broken
    // body; without one, it is the limit reached.
    let bytes = axum::body::to_bytes(body, limit).await.map_err(|_| {
        if declared.is_some() {
            NotesError::invalid("the body could not be read")
        } else {
            NotesError::TooLarge { limit }
        }
    })?;
    Ok(bytes.to_vec())
}
