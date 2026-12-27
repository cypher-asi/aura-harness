//! A planned stop of the processor (its runner stopped, restarted or
//! released, its node told to shut down, its app quitting): the run
//! under way goes back uncharged, and git and GitHub work under way
//! finishes first.
//!
//! ## Invariants
//!
//! - Only a cancel of [`MergeQueue::run`] is a planned stop. Its runs are
//!   put back ([`QueueState::put_back_stopped`]) and saved before the
//!   processor lets go of its lock, so the next processor finds nothing
//!   running and charges nothing. A stop that couldn't save that, an
//!   abort, a crash, a panic or a stall cut-off leaves the run marked
//!   running, and the next recovery charges it one attempt as before.
//! - A run in a step other than its checks (fetching and merging,
//!   landing) when the stop comes goes on for up to [`STOP_GRACE`]: a
//!   git or GitHub call killed half way can leave a ref locked, and a
//!   landing push under way is recorded rather than redone. It is cut
//!   off as soon as its checks start, or when it ends.
//! - A run whose integrator returned goes on, within the same grace,
//!   until its record and its entries' end are saved ([`Recording`]):
//!   its integrator ends the feed's run before it returns, so the feed
//!   alone would call a landing that reached the target "no git work",
//!   and the stop would drop it unrecorded and put it back uncharged.
//! - Checks are dropped at once: their processes go with them
//!   (`checks.rs`), and the run starts over from its merge next time. A
//!   run cut off after its landing reached the target is found there by
//!   its next run ("already on the target"), so nothing lands twice.
//! - A stop marked for trouble ([`MergeQueue::charge_next_stop`], the
//!   machine watchdog's) takes the same path, grace included, but its run
//!   keeps the attempt its claim charged
//!   ([`QueueState::put_back_charged`]) and fails after
//!   [`super::Limits::max_attempts`], as after a crash: a run that keeps
//!   stalling the lease can't loop.
//!
//! [`QueueState::put_back_stopped`]: crate::QueueState::put_back_stopped
//! [`QueueState::put_back_charged`]: crate::QueueState::put_back_charged

use super::{MergeQueue, Processor, QueueEvent};
use crate::live::Stage;
use crate::runs::RunCause;
use chrono::Utc;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Longest a step outside its checks may go on after a planned stop:
/// inside the runner's own wait for its processor (`runner.rs`
/// `STOP_WAIT`, 30 s) and the 30 s a service manager gives a node
/// between its stop signal and the kill.
pub(super) const STOP_GRACE: Duration = Duration::from_secs(20);
/// Why a planned stop's run was put back, as its record says.
const STOPPED: &str =
    "the queue stopped (a planned restart or release); the run went back uncharged";
/// How often a step let go on after a stop is looked at.
const LOOK: Duration = Duration::from_millis(20);

/// Whether a run in `phase` ([`crate::live::Feed::phase`]) is in git or
/// GitHub work that should finish rather than be cut off.
fn in_git_work(phase: Option<(Option<Stage>, Duration)>) -> bool {
    match phase {
        Some((Some(Stage::Build | Stage::Test), _)) | None => false,
        Some((None | Some(Stage::Merge | Stage::Land), _)) => true,
    }
}

/// Held from the moment a run's integrator returns until its record and
/// its entries' end are saved: a stop meanwhile lets the step finish
/// ([`MergeQueue::settle_for_stop`]). Dropped with its step, so a step
/// cut off clears it too.
#[must_use = "the run counts as being recorded only while this is held"]
pub(super) struct Recording<'a>(&'a AtomicBool);

impl Drop for Recording<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl MergeQueue {
    /// Mark the run under way as ended and being recorded, until the
    /// guard drops.
    pub(super) fn recording(&self) -> Recording<'_> {
        self.inner.recording.store(true, Ordering::SeqCst);
        Recording(&self.inner.recording)
    }

    /// Whether the step under way should go on after a planned stop:
    /// its run is being recorded, or is in git or GitHub work.
    pub(super) fn goes_on_after_stop(&self) -> bool {
        self.inner.recording.load(Ordering::SeqCst) || in_git_work(self.inner.feed.phase())
    }

    /// After a planned stop, poll `step` on while its run is being
    /// recorded or is in git or GitHub work, for up to [`STOP_GRACE`].
    /// Its end when it ended meanwhile; `None` when it is to be dropped:
    /// in its checks (or in none), or out of time.
    pub(super) async fn settle_for_stop<F: Future>(
        &self,
        mut step: Pin<&mut F>,
    ) -> Option<F::Output> {
        if !self.goes_on_after_stop() {
            return None;
        }
        tracing::info!(
            grace_s = STOP_GRACE.as_secs(),
            "The merge queue stops; the git work under way finishes first"
        );
        let deadline = tokio::time::Instant::now() + STOP_GRACE;
        loop {
            tokio::select! {
                ended = step.as_mut() => return Some(ended),
                () = tokio::time::sleep(LOOK) => {}
            }
            if !self.goes_on_after_stop() {
                return None;
            }
            if tokio::time::Instant::now() >= deadline {
                tracing::warn!(
                    "The git work didn't finish in time; the next run checks the target"
                );
                return None;
            }
        }
    }
}

impl Processor {
    /// Put this queue's runs back in their places: uncharged after a
    /// planned stop, charged one attempt after a stop for trouble
    /// ([`MergeQueue::charge_next_stop`]). A save that fails leaves them
    /// running, and the next processor charges them as after a crash
    /// (logged).
    pub(super) async fn put_back_stopped(&self) -> bool {
        let queue = &self.queue;
        let charge = lock(&queue.inner.charge).take();
        let max = queue.inner.limits.max_attempts;
        let put_back = queue
            .change(move |state| {
                let now = Utc::now();
                let cut = super::runs::cut_off(state);
                let failed = match &charge {
                    Some(why) => state.put_back_charged(now, max, why),
                    None => {
                        state.put_back_stopped(now);
                        Vec::new()
                    }
                };
                (cut, failed, charge)
            })
            .await;
        let clean = matches!(&put_back, Ok((_, _, None)));
        match put_back {
            Ok((cut, _, _)) if cut.is_empty() => {}
            Ok((cut, failed, charge)) => {
                queue.inner.feed.end(false);
                self.record_stopped(&cut, charge.as_deref()).await;
                let ids: Vec<_> = cut.into_iter().map(|entry| entry.id).collect();
                for id in &ids {
                    queue.inner.feed.take_marks(id);
                }
                let ids: Vec<&str> = ids.iter().map(|id| id.as_str()).collect();
                let entries = ids.join(", ");
                match charge {
                    Some(why) => {
                        tracing::warn!(%entries, %why, "The merge queue was stopped for trouble; its run is charged one attempt");
                    }
                    None => {
                        tracing::info!(%entries, "The merge queue stopped; its run waits again, uncharged");
                    }
                }
                queue.announce_finished(failed);
                queue.announce(QueueEvent::Changed);
            }
            Err(error) => {
                tracing::warn!(%error, "Could not put the stopped run back; the next start charges it");
            }
        }
        clean
    }
}

impl Processor {
    /// Record the run of `cut` a stop put back: a planned one
    /// ([`RunCause::Restart`]), or one for trouble saying `charge`
    /// ([`RunCause::Runner`]).
    async fn record_stopped(&self, cut: &[crate::entry::MergeEntry], charge: Option<&str>) {
        match charge {
            Some(why) => self.record_cut_off(cut, RunCause::Runner, why).await,
            None => self.record_cut_off(cut, RunCause::Restart, STOPPED).await,
        }
    }
}

impl MergeQueue {
    /// Charge the run the next stop cuts off one attempt, saying `why`:
    /// that stop is for trouble (the machine watchdog restarting a node
    /// whose lease renewal stalled), not a planned one. The mark lasts
    /// until a stop uses it.
    pub fn charge_next_stop(&self, why: impl Into<String>) {
        *lock(&self.inner.charge) = Some(why.into());
    }
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
