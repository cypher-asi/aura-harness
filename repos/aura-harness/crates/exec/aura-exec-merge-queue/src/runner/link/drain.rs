//! Draining the runner from the hub ([`RunnerApi::drain`]): it finishes
//! the run under way and starts no other, so the hub can give it a newer
//! build between entries rather than waiting until it next sleeps.

use super::RunnerLink;
use crate::entry::{EntryId, MergeStatus};
use crate::runner::{RunnerApi, RunnerError};
use std::time::Duration;

/// What the last mirror before the runner's machine is recycled found
/// ([`RunnerLink::mirror_last`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastMirror {
    /// Entries the runner had that the hub's queue lacked, now in it
    pub added: Vec<EntryId>,
    /// The entry the runner still has running, if any
    pub running: Option<EntryId>,
    /// The runner said it is drained: no step runs there, so an entry
    /// still running is one whose end it couldn't save
    pub drained: bool,
}

impl RunnerLink {
    /// Read the runner's queue once more and mirror it into the hub's,
    /// just before its machine is recycled: the end of a run since the
    /// last poll is only on that machine, and one that goes down first
    /// loses it for the hub, which shows the run testing for good
    /// (2026-12-08: q1457 failed its build seconds before an upgrade).
    ///
    /// # Errors
    /// The link was stopped, the runner can't be reached, or the hub's
    /// queue can't be saved: the machine is not to be recycled yet.
    pub async fn mirror_last(&self, finished: usize) -> Result<LastMirror, String> {
        if self.is_stopped() {
            return Err("the runner link was stopped".to_string());
        }
        let page = self
            .api
            .page(finished)
            .await
            .map_err(|error| format!("the runner can't be reached: {error}"))?;
        let running = page
            .entries
            .iter()
            .find(|entry| entry.status == MergeStatus::Running)
            .map(|entry| entry.id.clone());
        let added = self
            .local
            .mirror(self.filled(page.entries), &page.owner, page.hold)
            .await
            .map_err(|error| format!("the hub's queue can't be saved: {error}"))?;
        self.local
            .mirror_runs(&page.recent_runs, &page.owner)
            .await
            .map_err(|error| format!("the hub's runs can't be saved: {error}"))?;
        self.local.mirror_claims(page.claims);
        Ok(LastMirror {
            added,
            running,
            drained: page.drained,
        })
    }

    /// Switch ownership between runs. The caller must serialize this with polls,
    /// queue mutations, drain/restart/stop and other placement changes. Keep the
    /// cloud placement until this returns Ok; never substitute `stop` on error.
    ///
    /// # Errors
    /// The runner is busy, unreachable, or reconciliation/release failed. Retry
    /// with the same link. A failed drain expires without interrupting the run.
    pub async fn switch_local(&self) -> Result<(), String> {
        let hold = Duration::from_secs(120);
        let started = tokio::time::Instant::now();
        let remote_error =
            |error: RunnerError| format!("runner switch failed: {error}; retry later");
        if self.is_stopped() {
            return Err("runner link already stopped".to_string());
        }
        if !self.close_gate() {
            return Err("runner link already stopped".to_string());
        }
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
        if !self.match_pause(&page).await {
            return Err("could not reconcile queue pause; retry later".to_string());
        }
        self.reconcile_switch_page(page).await?;
        if started.elapsed() >= hold {
            return Err("runner drain expired; retry later".to_string());
        }
        let final_page = self.api.release_if_drained().await.map_err(remote_error)?;
        self.reconcile_switch_page(final_page).await?;
        self.take_local();
        self.local.wake_lease_waiter();
        Ok(())
    }

    async fn reconcile_switch_page(&self, page: crate::runner::RunnerPage) -> Result<(), String> {
        if page
            .entries
            .iter()
            .any(|e| e.status == crate::MergeStatus::Running)
        {
            return Err("runner snapshot contains a running entry".into());
        }
        if page.older != 0 {
            let known: std::collections::HashSet<_> =
                page.entries.iter().map(|e| (&e.branch, &e.head)).collect();
            if self
                .local
                .entries()
                .await
                .iter()
                .any(|e| !e.status.is_finished() && !known.contains(&(&e.branch, &e.head)))
            {
                return Err(
                    "incomplete runner history leaves a live local entry unresolved".into(),
                );
            }
        }
        self.local
            .import_mirror(self.filled(page.entries), page.owner)
            .await
            .map_err(|error| error.to_string())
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
