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
//! - Cancelling it is a planned stop: the run under way goes back
//!   uncharged before the loop ends, git work under way finishing first
//!   ([`super::stop`]). Only a run cut off any other way (an abort, a
//!   crash, a panic, a stall) counts toward its attempts.
//! - No step starts while the queue's GitHub login is refused
//!   ([`Processor::check_access`]): checked at start and before each step.
//! - No step starts while the queue is drained ([`MergeQueue::drain_for`]);
//!   the lease is still taken and renewed every turn.

use super::{ClaimState, MergeEntry, MergeQueue, Processor, POLL, SAVE_RETRY};
use crate::error::QueueError;
use crate::lease::RemoteLease;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

/// How long a loop that panicked waits before it starts again.
const RESTART_AFTER: Duration = Duration::from_secs(2);

/// What the loop does after one turn.
enum Next {
    /// Run the next step at once
    Now,
    /// Wait this long, or until woken by a push or the drain's end
    After(Duration),
    /// Wait this long, whatever comes
    Sleep(Duration),
    /// It was cancelled
    Cancelled(bool),
}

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
    /// running when cancelled goes back in its place uncharged
    /// ([`super::stop`]).
    pub async fn run(&self, cancel: CancellationToken) {
        self.supervise(cancel, None).await;
    }

    /// Run a desktop processor. Only app shutdown, not a processor
    /// restart for cloud handoff, relinquishes its local lease.
    pub async fn run_desktop(
        &self,
        cancel: CancellationToken,
        shutdown: CancellationToken,
        lease: Arc<RemoteLease>,
    ) {
        self.supervise(cancel, Some((shutdown, lease))).await;
    }

    async fn supervise(
        &self,
        cancel: CancellationToken,
        desktop: Option<(CancellationToken, Arc<RemoteLease>)>,
    ) {
        loop {
            let queue = self.clone();
            let token = cancel.clone();
            let desktop = desktop.clone();
            let task = tokio::spawn(async move { queue.run_loop(&token, desktop).await });
            let _abort = AbortOnDrop(task.abort_handle());
            match task.await {
                Ok(()) => return,
                Err(error) if error.is_panic() => {
                    tracing::error!(%error, "The merge queue's processor panicked; starting it again");
                    self.note_claim(ClaimState::Failed {
                        error: "the processor panicked; it starts again".to_string(),
                    });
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
    async fn run_loop(
        &self,
        cancel: &CancellationToken,
        desktop: Option<(CancellationToken, Arc<RemoteLease>)>,
    ) {
        let Some(processor) = self.wait_for_processor(cancel).await else {
            return;
        };
        if let Err(error) = processor.recover().await {
            tracing::error!(%error, "Could not recover the merge queue");
        }
        // At start, so an expired GitHub login shows before any push.
        processor.check_access().await;
        if !self.drive(&processor, cancel).await {
            return;
        }
        let Some((_, lease)) = desktop.filter(|(shutdown, _)| shutdown.is_cancelled()) else {
            return;
        };
        // Still under the processor lock. Never trust the cached page on
        // read failure or release while a save retry is outstanding.
        let store = self.inner.store.clone();
        let saved = super::blocking(move || store.load()).await;
        if !matches!(saved, Ok((state, _)) if super::runs::cut_off(&state).is_empty()) {
            tracing::warn!("Desktop queue not durably idle; waiting for lease expiry");
            return;
        }
        if let Err(error) = lease.release().await {
            tracing::warn!(%error, "Desktop lease release failed; waiting for expiry");
        }
    }

    async fn drive(&self, processor: &Processor, cancel: &CancellationToken) -> bool {
        loop {
            if !processor.wait_for_landing(cancel).await {
                return true;
            }
            let pause = match self.next_step(processor, cancel).await {
                Next::Now => continue,
                Next::After(pause) => pause,
                Next::Sleep(pause) => {
                    tokio::select! {
                        () = cancel.cancelled() => return true,
                        () = tokio::time::sleep(pause) => {}
                    }
                    continue;
                }
                Next::Cancelled(clean) => return clean,
            };
            tokio::select! {
                () = cancel.cancelled() => return true,
                () = self.inner.wake.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    /// One turn of the loop once the lease is held: expire, follow a
    /// changed target branch ([`MergeQueue::follow_target`]), end a hold
    /// whose target moved, then run a step, unless the login is refused
    /// or the queue is drained ([`MergeQueue::drain_for`]).
    async fn next_step(&self, processor: &Processor, cancel: &CancellationToken) -> Next {
        processor.expire().await;
        self.follow_target().await;
        processor.release_hold().await;
        if !processor.access_for_step().await {
            self.note_claim(ClaimState::LoginRefused);
            return Next::Sleep(POLL);
        }
        let _stepping = match self.begin_step() {
            Ok(stepping) => stepping,
            // Drained: woken when the drain ends, else at its end.
            Err(left) => {
                self.note_claim(ClaimState::Drained);
                return Next::After(left.min(POLL));
            }
        };
        self.note_claim(ClaimState::Stepping);
        let mut step = Box::pin(processor.step_renewing());
        tokio::select! {
            () = cancel.cancelled() => {}
            ended = &mut step => return self.after_step(processor, ended).await,
        }
        // A planned stop: git work under way finishes, checks are
        // dropped, and the run goes back uncharged (`stop.rs`).
        let settled = match self.settle_for_stop(step.as_mut()).await {
            Some(ended) => {
                let clean = ended.is_ok();
                self.after_step(processor, ended).await;
                clean
            }
            None => !self.goes_on_after_stop(),
        };
        drop(step);
        let saved = processor.put_back_stopped().await;
        Next::Cancelled(settled && saved)
    }

    /// What the loop does after a step `ended`.
    async fn after_step(
        &self,
        processor: &Processor,
        ended: Result<Option<Vec<MergeEntry>>, QueueError>,
    ) -> Next {
        match ended {
            Ok(Some(_)) => Next::Now,
            Ok(None) => {
                self.note_claim(ClaimState::NothingToStart);
                Next::After(POLL)
            }
            Err(QueueError::Stalled(why)) => {
                self.note_claim(ClaimState::Failed {
                    error: format!("its run was cut off: {why}"),
                });
                self.inner.feed.end(false);
                let stalled =
                    processor.recover_for(crate::runs::RunCause::Stall, super::runs::STALLED);
                if let Err(error) = stalled.await {
                    tracing::error!(%error, "Could not put back the run that was cut off");
                }
                Next::Now
            }
            Err(error) => {
                tracing::error!(%error, "The merge queue could not save its state");
                self.note_claim(ClaimState::Failed {
                    error: error.to_string(),
                });
                Next::After(SAVE_RETRY)
            }
        }
    }

    async fn wait_for_processor(&self, cancel: &CancellationToken) -> Option<Processor> {
        loop {
            match self.processor().await {
                Ok(Some(processor)) => return Some(processor),
                Ok(None) => {
                    tracing::info!("Another processor runs this merge queue; waiting");
                    self.note_claim(ClaimState::Locked);
                }
                Err(error) => {
                    tracing::warn!(%error, "Could not take the merge queue lock");
                    let error = error.to_string();
                    self.note_claim(ClaimState::LockFailed { error });
                }
            }
            tokio::select! {
                () = cancel.cancelled() => return None,
                () = tokio::time::sleep(POLL) => {}
            }
        }
    }
}
