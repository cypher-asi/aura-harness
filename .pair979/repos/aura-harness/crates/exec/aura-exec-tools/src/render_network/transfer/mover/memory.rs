//! [`MemoryMover`]: a [`ByteMover`] in memory, for tests here and in the
//! integration's crate. Hidden from docs; not a mover to ship.

use super::{part_path, ByteMover, MoveError};
use crate::render_network::transfer::limits::TransferTimes;
use crate::render_network::transfer::plan::UploadPart;
use crate::render_network::transfer::Progress;
use async_trait::async_trait;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Default)]
struct State {
    objects: HashMap<String, Vec<u8>>,
    failing_puts: VecDeque<MoveError>,
    failing_gets: VecDeque<MoveError>,
    failing_urls: HashMap<String, MoveError>,
    puts: usize,
    gets: usize,
}

/// URLs as keys of a map: a part sent is kept under its URL, and a file
/// fetched is read from it. Failures can be queued for the next calls.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct MemoryMover {
    state: Mutex<State>,
}

impl MemoryMover {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Serve `bytes` at `url`.
    pub fn seed(&self, url: &str, bytes: Vec<u8>) {
        self.state().objects.insert(url.to_string(), bytes);
    }

    /// What was sent to `url`, if anything.
    #[must_use]
    pub fn object(&self, url: &str) -> Option<Vec<u8>> {
        self.state().objects.get(url).cloned()
    }

    /// Fail the next sends with `errors`, in order.
    pub fn fail_puts(&self, errors: impl IntoIterator<Item = MoveError>) {
        self.state().failing_puts.extend(errors);
    }

    /// Fail the next fetches with `errors`, in order.
    pub fn fail_gets(&self, errors: impl IntoIterator<Item = MoveError>) {
        self.state().failing_gets.extend(errors);
    }

    /// Fail the next fetch of `url` with `error`.
    pub fn fail_get_of(&self, url: &str, error: MoveError) {
        self.state().failing_urls.insert(url.to_string(), error);
    }

    /// Sends tried, failed ones included.
    #[must_use]
    pub fn puts(&self) -> usize {
        self.state().puts
    }

    /// Fetches tried, failed ones included.
    #[must_use]
    pub fn gets(&self) -> usize {
        self.state().gets
    }
}

#[async_trait]
impl ByteMover for MemoryMover {
    async fn put_part(
        &self,
        part: &UploadPart,
        file: &Path,
        _times: &TransferTimes,
        progress: &Progress,
    ) -> Result<String, MoveError> {
        {
            let mut state = self.state();
            state.puts += 1;
            if let Some(error) = state.failing_puts.pop_front() {
                return Err(error);
            }
        }
        let bytes = super::read_part(file, part).await?;
        self.state().objects.insert(part.url.clone(), bytes);
        progress.add_bytes(part.len);
        Ok(format!("\"etag-{}\"", part.number))
    }

    async fn get_to_file(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        _times: &TransferTimes,
        progress: &Progress,
    ) -> Result<u64, MoveError> {
        let bytes = {
            let mut state = self.state();
            state.gets += 1;
            if let Some(error) = state.failing_gets.pop_front() {
                return Err(error);
            }
            if let Some(error) = state.failing_urls.remove(url) {
                return Err(error);
            }
            state
                .objects
                .get(url)
                .cloned()
                .ok_or(MoveError::Refused { status: 404 })?
        };
        let len = bytes.len() as u64;
        if len > max_bytes {
            return Err(MoveError::TooLarge { limit: max_bytes });
        }
        let partial = part_path(dest);
        let io = |e: std::io::Error| MoveError::Io(e.to_string());
        tokio::fs::write(&partial, &bytes).await.map_err(io)?;
        tokio::fs::rename(&partial, dest).await.map_err(io)?;
        progress.add_bytes(len);
        Ok(len)
    }
}
