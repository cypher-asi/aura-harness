//! The processor's loop, supervised so a queue never stops landing while
//! its process lives.
//!
//! ## Invariants
//!
//! - The loop runs in a task of its own. A panic in it ends that task
//!   only: its [`Processor`] drops the lock, its check's process group is
//!   killed ([`crate::checks`]), and the loop starts again after
//!   [`RESTART_AFTER`]. The restart recovers the entry it cut off, which
//!   runs again or fails after [`super::Limits::max_attempts`], so a
//!   panicking entry can't loop forever.
//! - Recovery runs as soon as the lock is held, before waiting for the
//!   landing lease: what this queue left running isn't running, whoever
//!   lands now.
//! - A run cut off for stalling ([`QueueError::Stalled`]) is recovered
//!   at once, as a crashed one would be at the next start: its entries
//!   go back in their place, and one that landed before it stalled is
//!   found on the target by its next run.
//! - Dropping [`MergeQueue::run`]'s future aborts the loop's task.
//! - No step starts while the queue's GitHub login is refused
//!   ([`Processor::check_access`]): checked at start and before each step.

use super::{MergeQueue, Processor, POLL, SAVE_RETRY};
use crate::error::QueueError;
use std::time::Duration;
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

/// How long a loop that panicked waits before it starts again.
const RESTART_AFTER: Duration = Duration::from_secs(2);

/// Aborts a task when dropped.
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl MergeQueue {
    /// Process entries until `cancel` fires: wait to become the processor,
    /// recover, then land one entry at a time, waiting for pushes while
    /// none is queued. A loop that panics starts again. An entry it was
    /// running when cancelled is recovered by the next processor.
    pub async fn run(&self, cancel: CancellationToken) {
        loop {
            let queue = self.clone();
            let token = cancel.clone();
            let task = tokio::spawn(async move { queue.run_loop(&token).await });
            let _abort = AbortOnDrop(task.abort_handle());
            match task.await {
                Ok(()) => return,
                Err(error) if error.is_panic() => {
                    tracing::error!(%error, "The merge queue's processor panicked; starting it again");
                }
                Err(error) => {
                    tracing::warn!(%error, "The merge queue's processor was stopped");
                    return;
                }
            }
            tokio::select! {
                () = cancel.cancelled() => return,
                () = tokio::time::sleep(RESTART_AFTER) => {}
            }
        }
    }

    /// One processor's life: until `cancel` fires, or it panics.
    async fn run_loop(&self, cancel: &CancellationToken) {
        let Some(processor) = self.wait_for_processor(cancel).await else {
            return;
        };
        if let Err(error) = processor.recover().await {
            tracing::error!(%error, "Could not recover the merge queue");
        }
        // At start, so an expired GitHub login shows before any push.
        processor.check_access().await;
        loop {
            if !processor.wait_for_landing(cancel).await {
                return;
            }
            processor.expire().await;
            processor.release_hold().await;
            if !processor.access_for_step().await {
                tokio::select! {
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(POLL) => {}
                }
                continue;
            }
            let step = tokio::select! {
                () = cancel.cancelled() => return,
                step = processor.step_renewing() => step,
            };
            let pause = match step {
                Ok(Some(_)) => continue,
                Ok(None) => POLL,
                Err(QueueError::Stalled(_)) => {
                    self.inner.feed.end(false);
                    if let Err(error) = processor.recover().await {
                        tracing::error!(%error, "Could not put back the run that was cut off");
                    }
                    continue;
                }
                Err(error) => {
                    tracing::error!(%error, "The merge queue could not save its state");
                    SAVE_RETRY
                }
            };
            tokio::select! {
                () = cancel.cancelled() => return,
                () = self.inner.wake.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    async fn wait_for_processor(&self, cancel: &CancellationToken) -> Option<Processor> {
        loop {
            match self.processor().await {
                Ok(Some(processor)) => return Some(processor),
                Ok(None) => tracing::info!("Another processor runs this merge queue; waiting"),
                Err(error) => tracing::warn!(%error, "Could not take the merge queue lock"),
            }
            tokio::select! {
                () = cancel.cancelled() => return None,
                () = tokio::time::sleep(POLL) => {}
            }
        }
    }
}
