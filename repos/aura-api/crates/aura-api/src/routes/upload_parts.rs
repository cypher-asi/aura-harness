//! Multipart uploads. Parts are replaceable until the caller publishes a
//! manifest with create-only semantics. Clients should finish their part
//! writes before publishing: Blob does not transact across these keys.

use super::uploads::{parse_path, store, DOWNLOAD_HEADERS};
use crate::auth::Caller;
use crate::blob::{BlobError, BlobStore, Overwrite};
use crate::error::ApiError;
use crate::state::AppState;
use crate::uploads::parts::{
    manifest_key, part_key, part_number, Manifest, NewUpload, MANIFEST_LIMIT, PART_BYTES,
};
use crate::uploads::{FileName, UploadError, UploadId};
use axum::body::{Body, HttpBody};
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::future::poll_fn;
use std::pin::Pin;

type UploadPath = Result<Path<(String, String)>, PathRejection>;
type PartPath = Result<Path<(String, String, String)>, PathRejection>;

#[derive(Debug, Serialize)]
struct StoredPart {
    part: u64,
    bytes: usize,
    sha256: String,
}

/// Store (or replace) one part of an unfinished upload.
pub(super) async fn put_part(
    State(state): State<AppState>,
    caller: Caller,
    path: PartPath,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name, part) = parse_part_path(path)?;
    let store = store(&state)?;
    let bytes = read_body(&headers, body, PART_BYTES, "a part").await?;
    let stored = StoredPart {
        part,
        bytes: bytes.len(),
        sha256: hex::encode(Sha256::digest(&bytes)),
    };
    if manifest_of(&store, &caller, &id, &name).await?.is_some() {
        return Err(UploadError::Complete.into());
    }
    store
        .put(
            &part_key(&caller.user, &id, &name, part),
            bytes,
            Overwrite::Allowed,
        )
        .await?;
    tracing::info!(upload_id = %id, part, bytes = stored.bytes, "upload part stored");
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(stored),
    ))
}

/// Return one part without exposing caller-supplied bytes as active content.
pub(super) async fn get_part(
    State(state): State<AppState>,
    caller: Caller,
    path: PartPath,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name, part) = parse_part_path(path)?;
    let bytes = store(&state)?
        .get(&part_key(&caller.user, &id, &name, part), PART_BYTES)
        .await?
        .ok_or(ApiError::NotFound("no such part"))?;
    Ok((DOWNLOAD_HEADERS, bytes))
}

/// Seal an upload with its caller-provided file size and digest.
pub(super) async fn complete(
    State(state): State<AppState>,
    caller: Caller,
    path: UploadPath,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_path(path)?;
    let store = store(&state)?;
    let bytes = read_body(&headers, body, MANIFEST_LIMIT, "a manifest").await?;
    let new: NewUpload = serde_json::from_slice(&bytes)
        .map_err(|_| UploadError::BadManifest("must be {bytes, sha256}"))?;
    let manifest = Manifest::new(new)?;
    if manifest_of(&store, &caller, &id, &name).await?.is_some() {
        return Err(UploadError::Complete.into());
    }
    let json = serde_json::to_vec(&manifest)
        .map_err(|_| UploadError::BadManifest("could not be written"))?;
    store
        .put(
            &manifest_key(&caller.user, &id, &name),
            json,
            Overwrite::Never,
        )
        .await
        .map_err(|error| match &error {
            BlobError::Rejected {
                code: Some(code), ..
            } if code == "blob_already_exists" => ApiError::from(UploadError::Complete),
            _ => ApiError::from(error),
        })?;
    tracing::info!(upload_id = %id, bytes = manifest.bytes, parts = manifest.parts, "upload complete");
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(manifest),
    ))
}

/// Return the published manifest, or 404 for an unfinished upload.
pub(super) async fn manifest(
    State(state): State<AppState>,
    caller: Caller,
    path: UploadPath,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_path(path)?;
    let store = store(&state)?;
    let manifest = manifest_of(&store, &caller, &id, &name)
        .await?
        .ok_or(ApiError::NotFound("no such upload manifest"))?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(manifest),
    ))
}

/// Read only the manifest, not the parts or the legacy single object.
pub(super) async fn manifest_of(
    store: &BlobStore,
    caller: &Caller,
    id: &UploadId,
    name: &FileName,
) -> Result<Option<Manifest>, ApiError> {
    let Some(json) = store
        .get(&manifest_key(&caller.user, id, name), MANIFEST_LIMIT)
        .await?
    else {
        return Ok(None);
    };
    let manifest = serde_json::from_slice(&json).map_err(|_| BlobError::Invalid {
        request: "GET",
        why: "invalid stored upload manifest",
    })?;
    Ok(Some(manifest))
}

fn parse_part_path(path: PartPath) -> Result<(UploadId, FileName, u64), UploadError> {
    let Path((id, name, part)) = path.map_err(|_| UploadError::BadPath)?;
    let (id, name) = parse_path(Ok(Path((id, name))))?;
    Ok((id, name, part_number(&part)?))
}

/// Reject oversized declarations immediately and enforce the same bound
/// on actual frames, including requests with no length or a false length.
async fn read_body(
    headers: &HeaderMap,
    mut body: Body,
    limit: usize,
    kind: &'static str,
) -> Result<Vec<u8>, UploadError> {
    let too_large = UploadError::TooLarge { kind, limit };
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|len| usize::try_from(len).map_or(true, |len| len > limit)) {
        return Err(too_large);
    }
    let mut bytes = Vec::new();
    while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        let frame = frame.map_err(|_| UploadError::Unreadable)?;
        if let Ok(chunk) = frame.into_data() {
            if chunk.len() > limit - bytes.len() {
                return Err(too_large);
            }
            bytes.extend_from_slice(&chunk);
        }
    }
    if bytes.is_empty() {
        return Err(UploadError::Empty);
    }
    Ok(bytes)
}
