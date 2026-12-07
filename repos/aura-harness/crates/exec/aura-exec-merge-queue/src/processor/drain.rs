//! Draining a queue: it finishes the step under way and starts no other
//! until the drain ends, so its process can be replaced at a safe point
//! between entries (the cloud runner taking the hub's newer build,
//! `docs/merge-queue-runner.md` §3).
//!
//! ## Invariants
//!
//! - Once [`MergeQueue::drained`] has said `true`, no step starts until
//!   the drain ends: the loop checks the drain and marks its step under
//!   way under one lock ([`MergeQueue::begin_step`]).
//! - A drain holds only for the time it was asked for, renewed by each
//!   ask: an asker that goes away (a hub closed mid-update) can't stop
//!   the queue for longer. A zero hold ends it at once.
//! - It lives in memory only: a new process starts undrained, which is
//!   what a drain for an update wants.
//! - The loop goes on taking and renewing the lease while drained, so
//!   no one reads the queue's lease as dead.

use super::MergeQueue;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// A queue's drain, and whether a step runs.
#[derive(Debug, Default)]
pub(super) struct Drain {
    /// Until when no step starts, if a drain was asked for
    until: Option<Instant>,
    /// A step runs now
    releasing: bool,
    stepping: bool,
}

impl Drain {
    /// The drain's time left at `now`; `None` when none holds (one whose
    /// time ran out is forgotten).
    fn left(&mut self, now: Instant) -> Option<Duration> {
        if self.releasing {
            return Some(Duration::from_secs(1));
        }
        let left = self.until.map(|until| until.saturating_duration_since(now));
        match left {
            Some(left) if !left.is_zero() => Some(left),
            _ => {
                self.until = None;
                None
            }
        }
    }
}

/// A step under way, marked on its queue's drain until dropped.
pub(super) struct Stepping<'a>(&'a Mutex<Drain>);

impl Drop for Stepping<'_> {
    fn drop(&mut self) {
        lock(self.0).stepping = false;
    }
}

impl MergeQueue {
    /// Start no step for `hold` from now, after the one under way; a zero
    /// hold ends the drain. Each ask renews the hold. Returns whether the
    /// queue is drained now ([`Self::drained`]).
    pub fn drain_for(&self, hold: Duration) -> bool {
        let drained = {
            let mut drain = lock(&self.inner.drain);
            drain.until = (!hold.is_zero()).then(|| Instant::now() + hold);
            drain.until.is_some() && !drain.stepping
        };
        if hold.is_zero() {
            tracing::info!("The merge queue's drain ended; it goes on");
            self.inner.wake.notify_one();
        } else {
            tracing::info!(hold_s = hold.as_secs(), drained, "The merge queue drains");
        }
        drained
    }

    /// Whether a drain holds and no step runs: nothing is landing, and
    /// nothing starts until the drain ends.
    #[must_use]
    pub fn drained(&self) -> bool {
        let mut drain = lock(&self.inner.drain);
        drain.left(Instant::now()).is_some() && !drain.stepping
    }

    /// Keep a currently idle drain in force across release, even if its
    /// original deadline passes. Dropping the guard restores that deadline.
    pub fn reserve_drained(&self) -> Option<impl Drop + '_> {
        struct Reservation<'a>(&'a Mutex<Drain>);
        impl Drop for Reservation<'_> {
            fn drop(&mut self) {
                lock(self.0).releasing = false;
            }
        }
        let mut drain = lock(&self.inner.drain);
        if drain.releasing || drain.stepping || drain.left(Instant::now()).is_none() {
            return None;
        }
        drain.releasing = true;
        Some(Reservation(&self.inner.drain))
    }

    /// Mark a step under way, unless a drain holds: then how long it has
    /// left, and no step may start.
    pub(super) fn begin_step(&self) -> Result<Stepping<'_>, Duration> {
        let mut drain = lock(&self.inner.drain);
        if let Some(left) = drain.left(Instant::now()) {
            return Err(left);
        }
        drain.stepping = true;
        Ok(Stepping(&self.inner.drain))
    }
}

fn lock(drain: &Mutex<Drain>) -> MutexGuard<'_, Drain> {
    drain.lock().unwrap_or_else(PoisonError::into_inner)
}
