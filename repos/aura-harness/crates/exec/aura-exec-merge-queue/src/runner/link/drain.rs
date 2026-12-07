//! Draining the runner from the hub ([`RunnerApi::drain`]): it finishes
//! the run under way and starts no other, so the hub can give it a newer
//! build between entries rather than waiting until it next sleeps.

use super::RunnerLink;
use crate::runner::{RunnerApi, RunnerError};
use std::time::Duration;

impl RunnerLink {
    /// Switch ownership between runs. The caller must serialize this with polls,
    /// queue mutations, drain/restart/stop and other placement changes. Keep the
    /// cloud placement until this returns Ok; never substitute `stop` on error.
    ///
    /// # Errors
    /// The runner is busy, unreachable, or reconciliation/release failed. Retry
    /// with the same link. A failed drain expires without interrupting the run.
    pub async fn switch_local(&self) -> Result<(), String> {
        use std::sync::atomic::Ordering;

        let hold = Duration::from_secs(120);
        let started = tokio::time::Instant::now();
        let remote_error =
            |error: RunnerError| format!("runner switch failed: {error}; retry later");
        if self.is_stopped() {
            return Err("runner link already stopped".to_string());
        }
        self.gate.store(false, Ordering::SeqCst);
        if !self.drain(hold).await.map_err(remote_error)? {
            return Err("runner is busy; retry later".to_string());
        }
        let page = self.api.page(usize::MAX).await.map_err(remote_error)?;
        if !page.drained
            || page
                .entries
                .iter()
                .any(|e| e.status == crate::MergeStatus::Running)
        {
            return Err("runner not idle and drained; retry later".to_string());
        }
        if page.older != 0 {
            return Err("runner returned an incomplete queue; cannot switch".to_string());
        }
        if !self.match_pause(&page).await {
            return Err("could not reconcile queue pause; retry later".to_string());
        }
        self.local
            .import_mirror(self.filled(page.entries), page.owner)
            .await
            .map_err(|error| error.to_string())?;
        if started.elapsed() >= hold {
            return Err("runner drain expired; retry later".to_string());
        }
        self.api.release().await.map_err(remote_error)?;
        self.stopped.store(true, Ordering::SeqCst);
        self.gate.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Ask the runner to drain for `hold` (a zero hold ends the drain);
    /// whether it is drained now.
    ///
    /// # Errors
    /// The runner couldn't be reached, or refused: one from before the
    /// call can't be drained.
    pub async fn drain(&self, hold: Duration) -> Result<bool, RunnerError> {
        RunnerApi::drain(self.api.as_ref(), hold).await
    }
}
