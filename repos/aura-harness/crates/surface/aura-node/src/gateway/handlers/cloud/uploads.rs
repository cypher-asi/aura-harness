//! `PUT /v1/cloud/upload-part`: one part of a file the hub sends ahead of
//! the message it is attached to (`aura_core_protocol::cloud::UploadPart`).
//!
//! Files a user attaches have no size limit (the user's decision; see
//! `aura_core_types::attachments`), and a message's frame does, so a file
//! comes here in parts of at most [`UPLOAD_PART_BYTES`] and is kept in the
//! node's data directory until its message's turn moves it to the agent's
//! workspace (`session::chat::attachments::stored`). Do not add a cap on
//! `size` here: the only bound is the part's.
//!
//! ## Invariants
//!
//! - Only the hub's node token opens the route, as every cloud route.
//! - The upload id and the name are checked to be one plain path
//!   component each before anything is written, and the store checks the
//!   folder again (`aura_exec_tools::uploads`), so nothing lands outside
//!   the received uploads.
//! - A part out of order changes nothing: the answer says where the next
//!   must start, so a broken transfer goes on from what is held.
//! - Uploads nothing wrote to for [`STALE_AFTER`] are removed when a new
//!   file starts: a message that never came doesn't keep its files.

use super::*;
use crate::gateway::session::received_uploads;
use aura_core_protocol::cloud::{UploadPart, UploadProgress, UPLOAD_PART_BYTES};
use aura_core_types::attachments::{is_sanitized, UploadId};
use aura_exec_tools::uploads::{IncomingPart, UploadError};

/// The largest body the route reads: one part.
pub(in crate::gateway) const PART_BODY_LIMIT: usize = 1024 * 1024;
const _: () = assert!(PART_BODY_LIMIT as u64 == UPLOAD_PART_BYTES);

/// How long a received file waits for its message before it is removed.
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// `PUT /v1/cloud/upload-part`.
pub(in crate::gateway) async fn upload_part_handler(
    State(state): State<RouterState>,
    Query(part): Query<UploadPart>,
    body: axum::body::Bytes,
) -> ApiResult<impl IntoResponse> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    let upload_id = UploadId::parse(&part.upload_id).map_err(|e| bad(e.to_string()))?;
    if !is_sanitized(&part.name) {
        return Err(bad("name is not one plain file name"));
    }
    if body.len() > PART_BODY_LIMIT {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "a part is at most 1 MiB".into(),
        ));
    }
    if body.is_empty() && part.size > 0 {
        return Err(bad("the part is empty"));
    }
    let store = received_uploads(&state.config.workspaces_path());
    if part.offset == 0 {
        let dropped = store.drop_stale(STALE_AFTER).await;
        if dropped > 0 {
            tracing::info!(dropped, "Removed received uploads no message came for");
        }
    }
    let incoming = IncomingPart {
        offset: part.offset,
        size: part.size,
        data: &body,
    };
    let held = store
        .receive_part(&upload_id, &part.name, incoming)
        .await
        .map_err(|error| refusal(&error))?;
    if held.complete {
        tracing::info!(upload_id = %upload_id, bytes = part.size, "Received an upload from the hub");
    }
    Ok(Json(UploadProgress {
        offset: held.offset,
        complete: held.complete,
    }))
}

/// What a part that could not be taken answers. The error names a path
/// in the node's data directory, which only its hub reads.
fn refusal(error: &UploadError) -> (StatusCode, String) {
    let status = match error {
        UploadError::BadName { .. } | UploadError::Escape { .. } => StatusCode::BAD_REQUEST,
        UploadError::Io { source, .. } if is_full(source) => StatusCode::INSUFFICIENT_STORAGE,
        UploadError::Io { source, .. } if source.kind() == std::io::ErrorKind::InvalidInput => {
            StatusCode::BAD_REQUEST
        }
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, format!("could not take the part: {error}"))
}

/// Whether `error` is the disk being full.
fn is_full(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded
    )
}
