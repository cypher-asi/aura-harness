//! Running transfers: an upload's parts in order and a download's files
//! one by one, each step tried again on errors worth retrying.

use super::limits::TransferTimes;
use super::mover::{ByteMover, MoveError};
use super::plan::{OutputFile, PartReceipt, UploadPlan};
use super::Progress;
use serde::Serialize;
use std::future::Future;
use std::path::Path;

/// Why a transfer stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransferError {
    /// One part or file couldn't be moved.
    #[error("{what} failed after {tries} {}: {source}", if *tries == 1 { "try" } else { "tries" })]
    Move {
        /// The part or file
        what: String,
        /// How many times it was tried
        tries: u32,
        /// The last attempt's error
        source: MoveError,
    },
    /// The download would pass `max_download_gb`.
    #[error(
        "stopped at the download limit ({limit} bytes, max_download_gb) after {done} files; \
         raise it or download fewer frames"
    )]
    Limit {
        /// The limit in bytes
        limit: u64,
        /// Files written before it
        done: u32,
    },
}

/// What a download did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DownloadSummary {
    /// Files written
    pub downloaded: u32,
    /// Files already there, skipped
    pub skipped: u32,
    /// Bytes written
    pub bytes: u64,
}

/// Run `attempt` until it succeeds, fails in a way not worth retrying,
/// or has been retried `times.retries` times, waiting
/// [`TransferTimes::backoff_for`] between tries.
async fn with_retries<T, F, Fut>(
    what: impl Fn() -> String,
    times: &TransferTimes,
    mut attempt: F,
) -> Result<T, TransferError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, MoveError>>,
{
    let mut retried = 0u32;
    loop {
        match attempt().await {
            Ok(value) => return Ok(value),
            Err(error) if error.is_retryable() && retried < times.retries => {
                tracing::debug!(%error, retried, "Retrying a Render transfer step");
                tokio::time::sleep(times.backoff_for(retried)).await;
                retried += 1;
            }
            Err(source) => {
                return Err(TransferError::Move {
                    what: what(),
                    tries: retried + 1,
                    source,
                })
            }
        }
    }
}

/// Send `file` by `plan`, a checked plan for it: every part's receipt.
///
/// # Errors
/// The first part that couldn't be sent, after its retries.
pub async fn run_upload(
    mover: &dyn ByteMover,
    file: &Path,
    plan: &UploadPlan,
    times: &TransferTimes,
    progress: &Progress,
) -> Result<Vec<PartReceipt>, TransferError> {
    let total = plan.parts.len();
    let mut receipts = Vec::with_capacity(total);
    for part in &plan.parts {
        let what = || format!("part {} of {total}", part.number);
        let etag =
            with_retries(what, times, || mover.put_part(part, file, times, progress)).await?;
        receipts.push(PartReceipt {
            number: part.number,
            etag,
        });
        progress.file_done();
    }
    Ok(receipts)
}

/// Fetch `files` (checked names) into `dir`, skipping those already
/// there with the size Render gives, writing at most `max_bytes` in all.
///
/// # Errors
/// The first file that couldn't be fetched after its retries, or the
/// limit reached.
pub async fn run_download(
    mover: &dyn ByteMover,
    dir: &Path,
    files: &[OutputFile],
    max_bytes: u64,
    times: &TransferTimes,
    progress: &Progress,
) -> Result<DownloadSummary, TransferError> {
    let mut summary = DownloadSummary {
        downloaded: 0,
        skipped: 0,
        bytes: 0,
    };
    for file in files {
        let dest = dir.join(&file.name);
        if is_there(&dest, file.size).await {
            summary.skipped += 1;
            progress.file_done();
            continue;
        }
        let room = max_bytes.saturating_sub(summary.bytes);
        if room == 0 || file.size.is_some_and(|size| size > room) {
            return Err(TransferError::Limit {
                limit: max_bytes,
                done: summary.downloaded,
            });
        }
        let what = || file.name.clone();
        let fetch = || mover.get_to_file(&file.url, &dest, room, times, progress);
        let written = with_retries(what, times, fetch).await?;
        summary.bytes += written;
        summary.downloaded += 1;
        progress.file_done();
    }
    Ok(summary)
}

/// Whether `dest` is already downloaded: there, and `size` long when
/// Render says how long.
pub async fn is_there(dest: &Path, size: Option<u64>) -> bool {
    match tokio::fs::metadata(dest).await {
        Ok(meta) => meta.is_file() && size.is_none_or(|size| meta.len() == size),
        Err(_) => false,
    }
}
