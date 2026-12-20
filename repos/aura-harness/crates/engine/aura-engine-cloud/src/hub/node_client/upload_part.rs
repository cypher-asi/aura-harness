//! A file sent to the node in parts (`PUT /v1/cloud/upload-part`), ahead
//! of the message it is attached to.
//!
//! Files a user attaches have no size limit (the user's decision; see
//! `aura_core_types::attachments`), so a file never goes in a message's
//! frame and is never held whole here: one part of
//! [`UPLOAD_PART_BYTES`] is read from disk and sent at a time.
//!
//! ## Invariants
//!
//! - The node says how much of the file it holds after every part, and
//!   the next part starts there: a part whose answer was lost, or a
//!   transfer picked up again, goes on from what the node has.
//! - A part that failed in a way that may pass (the proxy, a throttle, a
//!   token renewed meanwhile) is sent again a few times ([`RETRIES`]);
//!   sending a part twice is safe, the node takes it once.
//! - No error carries the file's bytes.

use std::path::Path;
use std::time::Duration;

use super::NodeClient;
use crate::{CloudError, CloudResult};
use aura_core_protocol::cloud::{UploadPart, UploadProgress, UPLOAD_PART_BYTES, UPLOAD_PART_PATH};
use aura_core_types::attachments::AttachmentRef;
use bytes::Bytes;
use reqwest::StatusCode;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const OP: &str = "send file";

/// The waits before each new try of a part that failed in a way that may
/// pass.
#[cfg(not(test))]
const RETRIES: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
#[cfg(test)]
const RETRIES: [Duration; 4] = [Duration::from_millis(2); 4];

/// How often the node may answer with another place than the part's end
/// before the transfer is given up: it is not taking what it is sent.
const MAX_REWINDS: usize = 8;

/// Why a part was not taken.
enum NotTaken {
    /// It may be taken when sent again
    ForNow(CloudError),
    /// Sending it again changes nothing
    ForGood(CloudError),
}

impl NodeClient {
    /// Whether files can be sent to the node: not over boxd's exec API,
    /// which carries JSON only.
    #[must_use]
    pub const fn takes_files(&self) -> bool {
        self.exec.is_none()
    }

    /// Send the file at `path` to the node as `reference`'s upload, a
    /// part at a time, calling `sent` with the bytes the node holds after
    /// each part. The node keeps it until the message that names it.
    ///
    /// # Errors
    ///
    /// When the file can't be read or is not the size `reference`
    /// records, the node refuses a part (a full disk, a node that takes
    /// no parts), or it can't be reached.
    pub async fn send_upload(
        &self,
        reference: &AttachmentRef,
        path: &Path,
        mut sent: impl FnMut(u64) + Send,
    ) -> CloudResult<()> {
        if !self.takes_files() {
            return Err(self.fail(OP, "the node is reached over exec, which carries no files"));
        }
        let unreadable = |err: std::io::Error| self.fail(OP, format!("{}: {err}", reference.name));
        let mut file = tokio::fs::File::open(path).await.map_err(unreadable)?;
        let size = file.metadata().await.map_err(unreadable)?.len();
        if size != reference.bytes {
            return Err(self.fail(
                OP,
                format!("{} changed after it was attached", reference.name),
            ));
        }
        let (mut offset, mut rewinds) = (0_u64, 0_usize);
        loop {
            file.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(unreadable)?;
            let mut chunk = Vec::new();
            (&mut file)
                .take(UPLOAD_PART_BYTES)
                .read_to_end(&mut chunk)
                .await
                .map_err(unreadable)?;
            let end = offset + chunk.len() as u64;
            let part = UploadPart {
                upload_id: reference.upload_id.to_string(),
                name: reference.name.clone(),
                offset,
                size,
            };
            let held = self.put_part(&part, Bytes::from(chunk)).await?;
            if held.complete {
                sent(size);
                return Ok(());
            }
            if held.offset != end {
                rewinds += 1;
            }
            // Whole on the node's count yet not complete, or going
            // nowhere: it is not taking what it is sent.
            if held.offset >= size || rewinds > MAX_REWINDS {
                return Err(self.fail(OP, format!("the node lost its place in {}", reference.name)));
            }
            offset = held.offset;
            sent(offset);
        }
    }

    /// Send one part, again while it fails in a way that may pass.
    async fn put_part(&self, part: &UploadPart, chunk: Bytes) -> CloudResult<UploadProgress> {
        let mut waits = RETRIES.iter();
        loop {
            let failed = match self.put_part_once(part, chunk.clone()).await {
                Ok(held) => return Ok(held),
                Err(NotTaken::ForGood(err)) => return Err(err),
                Err(NotTaken::ForNow(err)) => err,
            };
            let Some(wait) = waits.next() else {
                return Err(failed);
            };
            tracing::debug!(node = self.node(), error = %failed, "a part of a file was not taken; sending it again");
            tokio::time::sleep(*wait).await;
        }
    }

    async fn put_part_once(
        &self,
        part: &UploadPart,
        chunk: Bytes,
    ) -> Result<UploadProgress, NotTaken> {
        let token = self.token.current();
        let request = self
            .http
            .put(format!("{}{UPLOAD_PART_PATH}", self.base))
            .query(part)
            .bearer_auth(token.expose())
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(chunk);
        // What the proxy couldn't deliver or a link that dropped: the
        // node says what it holds when the part goes again.
        let response = (self.send_through(OP, request).await).map_err(NotTaken::ForNow)?;
        let status = response.status();
        if status.is_success() {
            return (response.json().await)
                .map_err(|err| NotTaken::ForNow(self.request_failure(OP, &err)));
        }
        let renewed =
            status == StatusCode::UNAUTHORIZED && self.token.renewed_from(&token).await.is_some();
        let passing = renewed
            || status == StatusCode::TOO_MANY_REQUESTS
            || status == StatusCode::REQUEST_TIMEOUT
            || (status.is_server_error() && status != StatusCode::INSUFFICIENT_STORAGE);
        let failure = self.response_failure(OP, response).await;
        Err(if passing {
            NotTaken::ForNow(failure)
        } else {
            NotTaken::ForGood(failure)
        })
    }
}

#[cfg(test)]
mod tests;
