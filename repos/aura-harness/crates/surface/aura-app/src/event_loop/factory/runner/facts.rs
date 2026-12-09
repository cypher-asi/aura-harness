//! Gathering what the supervisor decides on ([`Facts`]) after a poll:
//! the hub's own queue, the lease read from GitHub, and whether the
//! runner's node answered.

use super::probation;
use super::supervisor::{self, Facts, Ladder, Reach};
use super::RunnerHook;
use aura_exec_merge_queue::lease::{LeaseSeen, LeaseTimes, RemoteLease};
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
    /// the lease is read only while work waits, and the runs only while
    /// the runner is `on_probation`.
    pub(super) async fn facts(
        &self,
        state: Option<LinkState>,
        queue: &MergeQueue,
        lease: &mut LeaseRead,
        on_probation: bool,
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
        facts.node = super::lock(&self.linked_build)
            .as_ref()
            .and_then(|linked| linked.node.clone());
        if on_probation {
            facts.runs = queue.recent_runs(probation::PROBATION_RUNS).await;
        }
        if facts.queued || facts.running {
            facts.lease = lease.read(&self.lease).await;
        }
        facts
    }
}

impl RunnerHook {
    /// Whether the GitHub lease says the runner kept landing after the
    /// queue was handed back here ([`supervisor::runner_kept_lease`]); not
    /// when the lease can't be read.
    pub(super) async fn runner_kept_lease(&self, ladder: &Ladder) -> bool {
        match self.lease.seen().await {
            Ok(seen) => supervisor::runner_kept_lease(
                &seen,
                ladder.handed_back_at,
                LeaseTimes::default().ttl,
            ),
            Err(error) => {
                tracing::debug!(%error, "Could not read the merge queue's landing lease");
                false
            }
        }
    }
}

/// Finish each run the hub only mirrored that the target holds, while
/// no runner is linked to report it ([`MergeQueue::settle_landed_runs`]):
/// a hub that can't read its runner must not show a landed run testing
/// for good, nor count it as work waiting here.
pub(super) async fn settle_mirrored(queue: &MergeQueue) {
    if let Err(error) = queue.settle_landed_runs().await {
        tracing::warn!(%error, "Could not settle the runner's landed runs; tried again next poll");
    }
}
