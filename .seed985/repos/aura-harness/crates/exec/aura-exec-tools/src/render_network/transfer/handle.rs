//! [`TransferHandle`]: one running transfer, held by the task moving it.

use super::{Ended, Progress, Transfers};
use std::fmt;
use std::sync::Arc;

/// One running transfer, held by the task moving it. Dropped without
/// [`Self::finish`] or [`Self::fail`], it is marked failed.
pub struct TransferHandle {
    transfers: Arc<Transfers>,
    id: String,
    progress: Arc<Progress>,
    open: bool,
}

impl fmt::Debug for TransferHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransferHandle")
            .field("id", &self.id)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

impl TransferHandle {
    pub(super) const fn new(
        transfers: Arc<Transfers>,
        id: String,
        progress: Arc<Progress>,
    ) -> Self {
        Self {
            transfers,
            id,
            progress,
            open: true,
        }
    }

    /// The transfer's id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Its progress, for the mover.
    #[must_use]
    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    fn close(&mut self, ended: Option<Ended>) {
        self.open = false;
        self.transfers.end(&self.id, ended);
    }

    fn seconds(&self) -> u64 {
        let table = self.transfers.table();
        table
            .entries
            .iter()
            .find(|e| e.id == self.id)
            .map_or(0, |e| e.started.elapsed().as_secs())
    }

    /// It finished: `summary` for the agent, `result` for the status.
    pub fn finish(mut self, summary: String, result: serde_json::Value) {
        let seconds = self.seconds();
        self.close(Some(Ended {
            ok: true,
            summary,
            result: Some(result),
            seconds,
        }));
    }

    /// It failed because of `why`.
    pub fn fail(mut self, why: String) {
        let seconds = self.seconds();
        self.close(Some(Ended {
            ok: false,
            summary: why,
            result: None,
            seconds,
        }));
    }

    /// It never started (Render refused it): forget it without a notice,
    /// since the tool call reports the error itself.
    pub fn abandon(mut self) {
        self.close(None);
    }
}

impl Drop for TransferHandle {
    fn drop(&mut self) {
        if self.open {
            let seconds = self.seconds();
            self.close(Some(Ended {
                ok: false,
                summary: "stopped before it finished".to_string(),
                result: None,
                seconds,
            }));
        }
    }
}
