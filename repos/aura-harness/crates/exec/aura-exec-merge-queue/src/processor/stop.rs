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
//! - Checks are dropped at once: their processes go with them
//!   (`checks.rs`), and the run starts over from its merge next time. A
//!   run cut off after its landing reached the target is found there by
//!   its next run ("already on the target"), so nothing lands twice.
//!
//! [`QueueState::put_back_stopped`]: crate::QueueState::put_back_stopped

use super::{MergeQueue, Processor, QueueEvent};
use crate::live::Stage;
use chrono::Utc;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// Longest a step outside its checks may go on after a planned stop:
/// inside the runner's own wait for its processor (`runner.rs`
/// `STOP_WAIT`, 30 s) and the 30 s a service manager gives a node
/// between its stop signal and the kill.
pub(super) const STOP_GRACE: Duration = Duration::from_secs(20);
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

impl MergeQueue {
    /// After a planned stop, poll `step` on while it is in git or GitHub
    /// work, for up to [`STOP_GRACE`]. Its end when it ended meanwhile;
    /// `None` when it is to be dropped: in its checks (or in none), or
    /// out of time.
    pub(super) async fn settle_for_stop<F: Future>(
        &self,
        mut step: Pin<&mut F>,
    ) -> Option<F::Output> {
        if !in_git_work(self.inner.feed.phase()) {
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
            if !in_git_work(self.inner.feed.phase()) {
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
    /// Put this queue's runs back in their places, uncharged: the
    /// processor stops on purpose. A save that fails leaves them running,
    /// and the next processor charges them as after a crash (logged).
    pub(super) async fn put_back_stopped(&self) {
        let queue = &self.queue;
        let put_back = queue
            .change(|state| state.put_back_stopped(Utc::now()))
            .await;
        match put_back {
            Ok(ids) if ids.is_empty() => {}
            Ok(ids) => {
                queue.inner.feed.end(false);
                for id in &ids {
                    queue.inner.feed.take_marks(id);
                }
                let ids: Vec<&str> = ids.iter().map(|id| id.as_str()).collect();
                tracing::info!(entries = %ids.join(", "), "The merge queue stopped; its run waits again, uncharged");
                queue.announce(QueueEvent::Changed);
            }
            Err(error) => {
                tracing::warn!(%error, "Could not put the stopped run back; the next start charges it");
            }
        }
    }
}

#[cfg(test)]
mod tests;
