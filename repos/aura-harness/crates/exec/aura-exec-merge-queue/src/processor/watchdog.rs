//! Timing the processor's lease renewals: one still pending after
//! [`RENEWAL_STALL`] means something holds the lease's lock for good, and
//! the run is cut off (`lease.rs`, [`crate::QueueError::Stalled`]).
//!
//! ## Invariants
//!
//! - Only a renewal that is still pending counts, never the time since
//!   the last one: a long run between renewals (a cold build) is healthy
//!   and is never cut off for it.
//! - A renewal no longer waits for the run's landing push: the push lets
//!   go of the lease's lock while git talks to the remote, and a renewal
//!   made meanwhile answers from what the queue holds
//!   ([`crate::lease::RemoteLease::claim`], roadmap item 5). Its own git
//!   calls end within [`crate::config::GIT_TIMEOUT`]. So this is a
//!   backstop: waiting past [`RENEWAL_STALL`], the lease's ttl, means the
//!   lock is held for good by something unforeseen (q824 and q844 were
//!   the push, on builds from before item 5): the lease has lapsed by
//!   then, so cutting the run off gives nothing up.
//! - Cutting off drops the run: its git children are killed
//!   (`kill_on_drop`) and the lease's lock is freed. The processor
//!   recovers the entry (`supervise.rs`), and a run whose push had landed
//!   is found on the target by its next run and recorded merged without
//!   a second push.
//! - The queue keeps one [`Watch`] for all its lease calls, read from
//!   outside by [`super::MergeQueue::renewal_waited`]: the runner
//!   machine's node restarts itself on a renewal pending 6 minutes
//!   (`aura-node` `queue_watchdog`), before this cut-off and before the
//!   lease runs out. That restart stops the runner for trouble
//!   (`QueueRunner::stop_for_trouble`), so it uses up one of the running
//!   entry's attempts, as this cut-off does. This cut-off stays for nodes
//!   without systemd.

use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;

/// How long one lease renewal may wait before its run counts as stuck:
/// the lease's ttl ([`crate::lease::LeaseTimes`]).
pub(super) const RENEWAL_STALL: Duration = Duration::from_secs(10 * 60);

/// When the renewal under way started, if one is.
#[derive(Debug, Default)]
pub(super) struct Watch {
    pending_since: Mutex<Option<Instant>>,
}

impl Watch {
    /// A renewal starts now.
    fn begin(&self) {
        *self.slot() = Some(Instant::now());
    }

    /// The renewal ended, however it went.
    fn end(&self) {
        *self.slot() = None;
    }

    /// How long the renewal under way has waited at `now`; zero with none.
    pub(super) fn pending_for(&self, now: Instant) -> Duration {
        self.slot()
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.pending_since
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl super::MergeQueue {
    /// How long the lease call under way (a renewal beside a run, or a
    /// claim between steps) has waited; zero with none. Read by the
    /// machine's watchdog (the node's `queue_watchdog`), which restarts a
    /// node whose renewal stalls before the lease runs out.
    #[must_use]
    pub fn renewal_waited(&self) -> Duration {
        self.inner.renewals.pending_for(Instant::now())
    }
}

/// Marks a renewal under way on its [`Watch`] until dropped, so a renewal
/// cut off (its step ended first) ends too.
pub(super) struct Renewing<'a>(&'a Watch);

impl<'a> Renewing<'a> {
    pub(super) fn start(watch: &'a Watch) -> Self {
        watch.begin();
        Self(watch)
    }
}

impl Drop for Renewing<'_> {
    fn drop(&mut self) {
        self.0.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_a_renewal_still_pending_counts() {
        let watch = Watch::default();
        assert_eq!(watch.pending_for(Instant::now()), Duration::ZERO);
        {
            let _renewing = Renewing::start(&watch);
            tokio::time::sleep(Duration::from_secs(5)).await;
            assert_eq!(watch.pending_for(Instant::now()), Duration::from_secs(5));
        }
        assert_eq!(watch.pending_for(Instant::now()), Duration::ZERO);
    }
}
