//! `/v1/media/{media_id}/{name}`: the signed-in caller's generated media,
//! kept in the private Blob store as parts plus a manifest
//! ([`crate::media`]).
//!
//! | Route | What |
//! |---|---|
//! | `PUT .../parts/{part}` | Keep one part, at most [`PART_BYTES`]; 409 once the media is complete. |
//! | `PUT ...` | Complete it: the manifest, as JSON; 409 when it already is. |
//! | `GET ...` | The manifest, or 404 until it is complete. |
//! | `GET .../parts/{part}` | One part, as bytes. |
//! | `DELETE ...` | Delete the manifest and every part (204, there or not). |
//!
//! The caller is checked first, so a request without a sign-in gets 401
//! whatever else is wrong. A body is never read unbounded. Logs carry the
//! media id, part number and sizes only.

use crate::auth::Caller;
use crate::blob::{BlobStore, Overwrite};
use crate::error::ApiError;
use crate::media::{
    manifest_key, part_key, part_number, Manifest, MediaError, NewMedia, MANIFEST_LIMIT, MAX_PARTS,
    PART_BYTES,
};
use crate::state::AppState;
use crate::uploads::{FileName, UploadError, UploadId};
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// The path of a part: media id, name and part number.
type PartPath = Result<Path<(String, String, String)>, PathRejection>;
/// The path of media: media id and name.
type MediaPath = Result<Path<(String, String)>, PathRejection>;

/// What a stored part answers with.
#[derive(Debug, Serialize)]
struct StoredPart {
    part: u32,
    bytes: usize,
    sha256: String,
}

/// Keep the body as part `part` of the caller's media `media_id`/`name`.
pub(super) async fn put_part(
    State(state): State<AppState>,
    caller: Caller,
    path: PartPath,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name, part) = parse_part_path(path)?;
    let store = store(&state)?;
    let bytes = read_body(&headers, body, PART_BYTES).await?;
    if bytes.is_empty() {
        return Err(MediaError::Empty.into());
    }
    if manifest_of(&store, &caller, (&id, &name)).await?.is_some() {
        return Err(MediaError::Complete.into());
    }
    let (size, sha256) = (bytes.len(), hex::encode(Sha256::digest(&bytes)));
    // A part may be sent again until the manifest seals the media.
    store
        .put(
            &part_key(&caller.user, &id, &name, part),
            bytes,
            Overwrite::Allowed,
        )
        .await?;
    tracing::info!(media_id = %id, part, bytes = size, "media part stored");
    let stored = StoredPart {
        part,
        bytes: size,
        sha256,
    };
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(stored),
    ))
}

/// Complete the caller's media `media_id`/`name` with the manifest the
/// body gives.
pub(super) async fn complete(
    State(state): State<AppState>,
    caller: Caller,
    path: MediaPath,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_media_path(path)?;
    let store = store(&state)?;
    let body = read_body(&headers, body, MANIFEST_LIMIT).await?;
    let new: NewMedia = serde_json::from_slice(&body)
        .map_err(|_| MediaError::BadManifest("must be {bytes, content_type, sha256}"))?;
    let manifest = Manifest::new(new)?;
    if manifest_of(&store, &caller, (&id, &name)).await?.is_some() {
        return Err(MediaError::Complete.into());
    }
    let json = serde_json::to_vec(&manifest)
        .map_err(|_| MediaError::BadManifest("could not be written"))?;
    store
        .put(
            &manifest_key(&caller.user, &id, &name),
            json,
            Overwrite::Never,
        )
        .await?;
    tracing::info!(media_id = %id, bytes = manifest.bytes, parts = manifest.parts, "media complete");
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(manifest),
    ))
}

/// The manifest of the caller's media `media_id`/`name`.
pub(super) async fn manifest(
    State(state): State<AppState>,
    caller: Caller,
    path: MediaPath,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_media_path(path)?;
    let store = store(&state)?;
    let manifest = manifest_of(&store, &caller, (&id, &name))
        .await?
        .ok_or(ApiError::NotFound("no such media"))?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(manifest),
    ))
}

/// Part `part` of the caller's media `media_id`/`name`, as opaque bytes.
pub(super) async fn get_part(
    State(state): State<AppState>,
    caller: Caller,
    path: PartPath,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name, part) = parse_part_path(path)?;
    let store = store(&state)?;
    let bytes = store
        .get(&part_key(&caller.user, &id, &name, part), PART_BYTES)
        .await?
        .ok_or(ApiError::NotFound("no such part"))?;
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

/// Delete the caller's media `media_id`/`name`, its manifest first: 204
/// whether or not it was there.
pub(super) async fn delete(
    State(state): State<AppState>,
    caller: Caller,
    path: MediaPath,
) -> Result<impl IntoResponse, ApiError> {
    let (id, name) = parse_media_path(path)?;
    let store = store(&state)?;
    let mut keys = vec![manifest_key(&caller.user, &id, &name)];
    keys.extend((0..MAX_PARTS).map(|part| part_key(&caller.user, &id, &name, part)));
    store.delete(&keys).await?;
    tracing::info!(media_id = %id, "media deleted");
    Ok((
        StatusCode::NO_CONTENT,
        [(header::CACHE_CONTROL, "no-store")],
    ))
}

/// The stored manifest of the caller's media, `None` before it is
/// complete.
async fn manifest_of(
    store: &BlobStore,
    caller: &Caller,
    (id, name): (&UploadId, &FileName),
) -> Result<Option<Manifest>, ApiError> {
    let Some(json) = store
        .get(&manifest_key(&caller.user, id, name), MANIFEST_LIMIT)
        .await?
    else {
        return Ok(None);
    };
    let manifest = serde_json::from_slice(&json).map_err(|_| crate::blob::BlobError::Invalid {
        request: "GET",
        why: "the stored manifest isn't one",
    })?;
    Ok(Some(manifest))
}

fn parse_media_path(path: MediaPath) -> Result<(UploadId, FileName), UploadError> {
    let Path((id, name)) = path.map_err(|_| UploadError::BadPath)?;
    Ok((UploadId::parse(&id)?, FileName::parse(&name)?))
}

fn parse_part_path(path: PartPath) -> Result<(UploadId, FileName, u32), ApiError> {
    let Path((id, name, part)) = path.map_err(|_| UploadError::BadPath)?;
    Ok((
        UploadId::parse(&id)?,
        FileName::parse(&name)?,
        part_number(&part)?,
    ))
}

/// The Blob store, or 503 when none is configured.
fn store(state: &AppState) -> Result<Arc<BlobStore>, ApiError> {
    state
        .uploads
        .as_ref()
        .map(Arc::clone)
        .ok_or(ApiError::UploadsUnavailable)
}

/// The body, at most `limit` bytes: a `Content-Length` over it is refused
/// before reading.
async fn read_body(headers: &HeaderMap, body: Body, limit: usize) -> Result<Vec<u8>, MediaError> {
    let too_large = MediaError::TooLarge("a part may be at most 4 MiB, a manifest 4 KiB");
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|len| usize::try_from(len).map_or(true, |len| len > limit)) {
        return Err(too_large);
    }
    let bytes = axum::body::to_bytes(body, limit).await.map_err(|_| {
        if declared.is_some() {
            MediaError::Unreadable
        } else {
            too_large.clone()
        }
    })?;
    Ok(bytes.to_vec())
}
