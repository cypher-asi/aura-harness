//! Gathering what the supervisor decides on ([`Facts`]) after a poll:
//! the hub's own queue, the lease read from GitHub, and whether the
//! runner's node answered.

use super::supervisor::{Facts, Reach};
use super::RunnerHook;
use aura_exec_merge_queue::lease::{LeaseSeen, RemoteLease};
use aura_exec_merge_queue::runner::LinkState;
use aura_exec_merge_queue::MergeQueue;
use std::time::{Duration, Instant};

/// How often the lease is read from GitHub while work waits.
const LEASE_EVERY: Duration = Duration::from_secs(60);

/// The lease as last read, at most every [`LEASE_EVERY`].
#[derive(Default)]
pub(super) struct LeaseRead {
    at: Option<Instant>,
    seen: Option<LeaseSeen>,
}

impl LeaseRead {
    /// The lease, read again when the last read is older than
    /// [`LEASE_EVERY`]; `None` when it couldn't be read (logged).
    pub(super) async fn read(&mut self, lease: &RemoteLease) -> Option<LeaseSeen> {
        if self.at.is_some_and(|at| at.elapsed() < LEASE_EVERY) {
            return self.seen.clone();
        }
        self.at = Some(Instant::now());
        self.seen = match lease.seen().await {
            Ok(seen) => Some(seen),
            Err(error) => {
                tracing::debug!(%error, "Could not read the merge queue's landing lease");
                None
            }
        };
        self.seen.clone()
    }
}

impl RunnerHook {
    /// What the poll that found `state` and `queue` as they are says;
    /// the lease is read only while work waits.
    pub(super) async fn facts(
        &self,
        state: Option<LinkState>,
        queue: &MergeQueue,
        lease: &mut LeaseRead,
    ) -> Facts {
        let page = queue.page(0).await;
        let entries = queue.entries().await;
        let mut facts = Facts::of(&entries, chrono::Utc::now());
        facts.held = page.held.is_some() || page.paused.is_some();
        facts.reach = if state == Some(LinkState::Runner) {
            Reach::Answers
        } else {
            Reach::Silent
        };
        self.recheck_build().await;
        facts.outdated = super::lock(&self.outdated).clone();
        let drain = *super::lock(&self.drain);
        facts.drained = drain.drained;
        facts.drain_refused = drain.refused;
        if facts.queued || facts.running {
            facts.lease = lease.read(&self.lease).await;
        }
        facts
    }
}
