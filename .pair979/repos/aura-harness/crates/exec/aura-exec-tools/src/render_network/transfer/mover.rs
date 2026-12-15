//! Moving bytes to and from presigned URLs: the [`ByteMover`] seam,
//! [`HttpMover`] over HTTP, and [`MemoryMover`] for tests.
//!
//! A mover makes one attempt; [`super::run`] decides on retries from
//! [`MoveError::is_retryable`] (5xx, network errors and timeouts; never a
//! 4xx). No error carries a URL: presigned URLs are signed.

use super::limits::TransferTimes;
use super::plan::UploadPart;
use super::Progress;
use async_trait::async_trait;
use futures_util::StreamExt;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

mod memory;
pub use memory::MemoryMover;

/// Why one attempt to move bytes failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MoveError {
    /// The link was refused as expired or not allowed.
    #[error("the transfer link expired or was refused (HTTP {status}); start the transfer again")]
    Expired {
        /// The HTTP status
        status: u16,
    },
    /// The store refused the request.
    #[error("the store refused the transfer (HTTP {status})")]
    Refused {
        /// The HTTP status
        status: u16,
    },
    /// The store failed.
    #[error("the store failed (HTTP {status})")]
    Server {
        /// The HTTP status
        status: u16,
    },
    /// The store couldn't be reached.
    #[error("could not reach the store: {0}")]
    Network(String),
    /// One attempt ran past its time.
    #[error("no answer within {secs}s")]
    TimedOut {
        /// The time limit
        secs: u64,
    },
    /// No bytes came for too long.
    #[error("stalled: no bytes for {secs}s")]
    Stalled {
        /// The stall limit
        secs: u64,
    },
    /// More bytes came than allowed.
    #[error("the file passed {limit} bytes, the most this download may still write")]
    TooLarge {
        /// The cap
        limit: u64,
    },
    /// The store took a part but gave no ETag for it.
    #[error("the store gave no receipt (ETag) for the part")]
    NoReceipt,
    /// A local file couldn't be read or written.
    #[error("{0}")]
    Io(String),
}

impl MoveError {
    /// Whether trying again could help.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::Server { .. } | Self::Network(_) | Self::TimedOut { .. }
        )
    }

    /// The error for an HTTP `status` that isn't a success.
    #[must_use]
    pub const fn from_status(status: u16) -> Self {
        match status {
            401 | 403 => Self::Expired { status },
            500..=599 => Self::Server { status },
            _ => Self::Refused { status },
        }
    }
}

/// Sends parts and fetches files, one attempt each.
#[async_trait]
pub trait ByteMover: Send + Sync {
    /// Send bytes `part.offset..+part.len` of `file` to `part.url`:
    /// the store's receipt (ETag). Adds the part's bytes to `progress`
    /// once it is taken.
    async fn put_part(
        &self,
        part: &UploadPart,
        file: &Path,
        times: &TransferTimes,
        progress: &Progress,
    ) -> Result<String, MoveError>;

    /// Fetch `url` into `dest`, through `<dest>.part` renamed once
    /// complete, writing at most `max_bytes`: how many it wrote. Bytes
    /// count in `progress` as they come, and are taken back on failure.
    async fn get_to_file(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        times: &TransferTimes,
        progress: &Progress,
    ) -> Result<u64, MoveError>;
}

/// `dest` with `.part` added: where a download is written until done.
#[must_use]
pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// [`ByteMover`] over HTTP.
#[derive(Debug, Clone, Default)]
pub struct HttpMover {
    http: reqwest::Client,
}

impl HttpMover {
    /// A mover sending through `http`.
    #[must_use]
    pub const fn new(http: reqwest::Client) -> Self {
        Self { http }
    }
}

fn network(error: &reqwest::Error, limit: std::time::Duration) -> MoveError {
    if error.is_timeout() {
        return MoveError::TimedOut {
            secs: limit.as_secs(),
        };
    }
    // `without_url`: the URL is signed.
    let error = error_without_url(error);
    MoveError::Network(error)
}

fn error_without_url(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    if let Some(url) = error.url() {
        text = text.replace(url.as_str(), "<url>");
    }
    text
}

async fn read_part(file: &Path, part: &UploadPart) -> Result<Vec<u8>, MoveError> {
    let io = |e: std::io::Error| MoveError::Io(format!("reading the archive: {e}"));
    let mut handle = tokio::fs::File::open(file).await.map_err(io)?;
    handle
        .seek(std::io::SeekFrom::Start(part.offset))
        .await
        .map_err(io)?;
    let len = usize::try_from(part.len).map_err(|_| MoveError::Io("part too large".into()))?;
    let mut bytes = vec![0u8; len];
    handle.read_exact(&mut bytes).await.map_err(io)?;
    Ok(bytes)
}

#[async_trait]
impl ByteMover for HttpMover {
    async fn put_part(
        &self,
        part: &UploadPart,
        file: &Path,
        times: &TransferTimes,
        progress: &Progress,
    ) -> Result<String, MoveError> {
        let bytes = read_part(file, part).await?;
        let response = self
            .http
            .put(&part.url)
            .header(reqwest::header::CONTENT_LENGTH, part.len)
            .body(bytes)
            .timeout(times.chunk)
            .send()
            .await
            .map_err(|e| network(&e, times.chunk))?;
        let status = response.status();
        if !status.is_success() {
            return Err(MoveError::from_status(status.as_u16()));
        }
        let etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .filter(|etag| !etag.is_empty())
            .ok_or(MoveError::NoReceipt)?;
        progress.add_bytes(part.len);
        Ok(etag)
    }

    async fn get_to_file(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        times: &TransferTimes,
        progress: &Progress,
    ) -> Result<u64, MoveError> {
        let partial = part_path(dest);
        let mut written = 0u64;
        let fetch = self.fetch(url, &partial, max_bytes, times, progress, &mut written);
        let outcome =
            tokio::time::timeout(times.file, fetch)
                .await
                .unwrap_or(Err(MoveError::TimedOut {
                    secs: times.file.as_secs(),
                }));
        match outcome {
            Ok(()) => {
                tokio::fs::rename(&partial, dest)
                    .await
                    .map_err(|e| MoveError::Io(format!("saving {}: {e}", dest.display())))?;
                Ok(written)
            }
            Err(error) => {
                progress.take_back(written);
                // Best effort: a stray `.part` is overwritten next time.
                let _ = tokio::fs::remove_file(&partial).await;
                Err(error)
            }
        }
    }
}

impl HttpMover {
    async fn fetch(
        &self,
        url: &str,
        partial: &Path,
        max_bytes: u64,
        times: &TransferTimes,
        progress: &Progress,
        written: &mut u64,
    ) -> Result<(), MoveError> {
        let response = tokio::time::timeout(times.stall, self.http.get(url).send())
            .await
            .map_err(|_| MoveError::Stalled {
                secs: times.stall.as_secs(),
            })?
            .map_err(|e| network(&e, times.file))?;
        let status = response.status();
        if !status.is_success() {
            return Err(MoveError::from_status(status.as_u16()));
        }
        if response.content_length().is_some_and(|len| len > max_bytes) {
            return Err(MoveError::TooLarge { limit: max_bytes });
        }
        let io = |e: std::io::Error| MoveError::Io(format!("writing {}: {e}", partial.display()));
        let mut out = tokio::fs::File::create(partial).await.map_err(io)?;
        let mut stream = response.bytes_stream();
        loop {
            let next = tokio::time::timeout(times.stall, stream.next())
                .await
                .map_err(|_| MoveError::Stalled {
                    secs: times.stall.as_secs(),
                })?;
            let Some(chunk) = next else { break };
            let chunk = chunk.map_err(|e| network(&e, times.file))?;
            let len = chunk.len() as u64;
            if written.saturating_add(len) > max_bytes {
                return Err(MoveError::TooLarge { limit: max_bytes });
            }
            out.write_all(&chunk).await.map_err(io)?;
            *written += len;
            progress.add_bytes(len);
        }
        out.flush().await.map_err(io)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
