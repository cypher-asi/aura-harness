//! The runner's scan of the repo's open PRs on GitHub
//! ([`crate::scan`]): it runs only while the runner holds the landing
//! lease, so the queue that lands is the one the scan's duplicate check
//! reads. A hub that took the queue over scans instead.
//!
//! The runner has no registry of agents: a PR's owner is the agent code
//! its branch ends with (`aura/<slug>-<code>`), as `agent_name`. The
//! hub, mirroring the entry, fills in the agent from its registry
//! ([`super::RunnerLink::with_origins`]).

use super::QueueRunner;
use crate::forge::Forge;
use crate::scan::{scan, ScanError, ScanReport};
use std::sync::Arc;
use std::time::Duration;

/// How often the runner scans while it holds the lease.
pub const RUNNER_SCAN_EVERY: Duration = Duration::from_secs(5 * 60);

impl QueueRunner {
    /// One scan of `forge`'s open PRs into this runner's queue; `None`
    /// when the runner doesn't hold the landing lease, so it doesn't scan,
    /// or leads lanes: its queue takes no push then, and the branch
    /// intake ([`super::intake`]) routes every agent's push to a lane.
    ///
    /// # Errors
    /// GitHub couldn't be read, or the queue couldn't take an entry.
    pub async fn scan_once(&self, forge: &dyn Forge) -> Result<Option<ScanReport>, ScanError> {
        if self.lanes.is_some() || !self.lease.holds().await {
            return Ok(None);
        }
        let target = crate::target::resolve_target(&self.queue.repo().top).await;
        let owner = |code: &str| Some(super::intake::owner_of_code(code));
        scan(&self.queue, forge, &target, &owner).await.map(Some)
    }

    /// Scan `forge` every [`RUNNER_SCAN_EVERY`] until the runner stops.
    pub fn scan_github(self: &Arc<Self>, forge: Arc<dyn Forge>) {
        let runner = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                match runner.scan_once(forge.as_ref()).await {
                    Ok(Some(report)) if !report.queued.is_empty() => {
                        tracing::info!(
                            queued = report.queued.len(),
                            "The runner queued PRs found on GitHub"
                        );
                    }
                    Ok(_) => {}
                    Err(error) => {
                        tracing::debug!(%error, "The runner could not scan GitHub's open PRs");
                    }
                }
                tokio::select! {
                    () = runner.cancel.cancelled() => return,
                    () = tokio::time::sleep(RUNNER_SCAN_EVERY) => {}
                }
            }
        });
    }
}
