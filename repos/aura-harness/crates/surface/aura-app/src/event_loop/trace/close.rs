//! Closing runs: one as its session resets, every one as the app quits.
//!
//! A run whose last turn was written up already is left as it is
//! ([`aura_agent_trace::RunRecorder::close`]), so a quit closes only the
//! runs that changed since. Those are written up at the same time, each
//! on a blocking thread, and the quit waits for them only until its
//! deadline: a write cut off leaves the files of the last write-up,
//! which are each replaced whole.

use super::{lock, LiveRun, Traces};
use aura_core_types::AgentId;
use tracing::{info, warn};

impl Traces {
    /// Finish the run of `agent`, so its next turn starts a new run.
    pub(crate) fn close(&self, agent: AgentId) {
        let run = lock(&self.live).remove(&agent);
        if let Some(router) = &self.router {
            router.detach(agent);
        }
        if let Some(run) = run {
            run.recorder.close();
        }
    }

    /// Close every open run at once, waiting for them until `deadline`.
    /// Returns how many were still being written then.
    pub(crate) async fn close_all_within(&self, deadline: tokio::time::Instant) -> usize {
        let runs: Vec<(AgentId, LiveRun)> = lock(&self.live).drain().collect();
        let count = runs.len();
        let closing: Vec<_> = runs
            .into_iter()
            .map(|(agent, run)| {
                if let Some(router) = &self.router {
                    router.detach(agent);
                }
                let recorder = run.recorder;
                tokio::task::spawn_blocking(move || recorder.close().is_some())
            })
            .collect();
        let mut written = 0;
        let mut left = 0;
        for closed in closing {
            match tokio::time::timeout_at(deadline, closed).await {
                Ok(Ok(true)) => written += 1,
                Ok(Ok(false)) => {}
                Ok(Err(error)) => warn!(%error, "Closing a run trace failed"),
                Err(_) => left += 1,
            }
        }
        if left > 0 {
            warn!(left, "Quitting before every run trace was written up");
        }
        info!(runs = count, written, "Closed the run traces");
        left
    }
}
