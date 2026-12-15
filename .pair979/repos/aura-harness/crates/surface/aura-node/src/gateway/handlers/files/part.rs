//! `/api/read-file-part`: raw bytes of a workspace file, one bounded
//! range at a time, for a hub copying a large file off the machine (a
//! video an agent made) without holding it whole on either side.
//!
//! The path goes through the same canonicalizing resolver as
//! `/api/read-file`, so nothing outside the workspace is read. A range is
//! at most [`MAX_PART_BYTES`]; the file's whole size comes back in
//! [`FILE_SIZE_HEADER`], so the caller knows how many ranges to ask for.

use super::{error_response, require_kind, resolve_allowed};
use crate::gateway::RouterState;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// The most bytes one call returns: 4 MiB, under the 5 MiB a
/// `/api/read-file` answer may be.
pub(crate) const MAX_PART_BYTES: u64 = 4 * 1024 * 1024;

/// The response header that gives the file's whole size.
pub(crate) const FILE_SIZE_HEADER: &str = "x-file-size";

#[derive(Debug, Deserialize)]
pub(in crate::gateway) struct ReadPartQuery {
    path: String,
    #[serde(default)]
    offset: u64,
    #[serde(default = "default_len")]
    len: u64,
}

const fn default_len() -> u64 {
    MAX_PART_BYTES
}

pub(in crate::gateway) async fn read_file_part_handler(
    State(state): State<RouterState>,
    Query(query): Query<ReadPartQuery>,
) -> Response {
    let resolved = match resolve_allowed(&state, &query.path) {
        Ok(p) => p,
        Err(rejection) => return rejection.into_response(),
    };
    if let Err(response) = require_kind(&resolved, |m| m.is_file(), "path is not a file").await {
        return response.into_response();
    }
    match read_part(&resolved, query.offset, query.len.min(MAX_PART_BYTES)).await {
        Ok((bytes, size)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                (
                    header::HeaderName::from_static(FILE_SIZE_HEADER),
                    size.to_string(),
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("{e}: {}", resolved.display()),
        )
        .into_response(),
    }
}

/// At most `len` bytes of `path` from `offset`, and the file's size. An
/// offset at or past the end gives no bytes.
async fn read_part(
    path: &std::path::Path,
    offset: u64,
    len: u64,
) -> std::io::Result<(Vec<u8>, u64)> {
    let mut file = tokio::fs::File::open(path).await?;
    let size = file.metadata().await?.len();
    let len = len.min(size.saturating_sub(offset));
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    if len > 0 {
        file.seek(std::io::SeekFrom::Start(offset)).await?;
        file.take(len).read_to_end(&mut bytes).await?;
    }
    Ok((bytes, size))
}
