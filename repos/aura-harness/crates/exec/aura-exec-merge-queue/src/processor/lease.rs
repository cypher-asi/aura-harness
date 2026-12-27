//! The processor and the landing lease ([`crate::lease`]): it lands only
//! while its integrator holds the lease, keeps renewing it while a run
//! takes long, and cuts off a run that stopped moving.
//!
//! Without a lease ([`Integrator::own_landing`]'s default) every check
//! passes at once and the processor works as it always did.
//!
//! ## Invariants
//!
//! - A renewal never stops the run from being polled, and never waits
//!   for the run's landing push. The push
//!   ([`crate::lease::RemoteLease::push_fenced`]) lets go of the lease's
//!   lock while git talks to the remote, and a renewal made meanwhile
//!   answers from what the queue holds (roadmap item 5). Before that, a
//!   renewal awaited in place of the run waited for a lock only the
//!   unpolled run could free, and the processor hung for good after main
//!   had moved (q824 on 2026-12-03). The run and the renewals are still
//!   two futures polled side by side ([`Processor::step_renewing_every`]).
//! - A run renews the lease only while it moves. One that stays in a
//!   step other than its checks past [`Limits::stall`] (fetching and
//!   merging, landing: git and GitHub calls that each end within
//!   minutes) is cut off: its future is dropped (a check's processes go
//!   with it, `checks.rs`), and the step ends in
//!   [`QueueError::Stalled`], which the loop answers with a recovery
//!   (`supervise.rs`). The checks have their own limit
//!   ([`Limits::entry_timeout`]). So no hang, whatever its cause, holds
//!   the lease and the queue for good: the processor starts over, and a
//!   processor that can't, dies with its renewals and loses the lease.
//! - A run whose lease renewal waits past [`RENEWAL_STALL`] is cut off
//!   the same way, in any step ([`super::watchdog`]). A renewal no longer
//!   waits for a landing push, so this is a backstop for one stuck on
//!   anything else (a claim's own git calls end within their timeout).
//!   It comes 20 minutes before the step limit, and needs no step
//!   reported to the feed.
//! - Every lease call, a renewal beside a run or a claim between steps,
//!   is timed on the queue's one [`Watch`]: one processor makes one call
//!   at a time. [`super::MergeQueue::renewal_waited`] reads it, so the
//!   machine's watchdog restarts a node whose renewal stalls (the node's
//!   `queue_watchdog`) well before this cut-off.
//! - A queue that doesn't hold the lease claims it once per [`POLL`], or
//!   at once when a release by hand freed it (`lease_release.rs`), and
//!   starts no step. It logs the holder, with its repo, once per holder:
//!   a renewal moves only the holder's expiry, and logging each one,
//!   unlabelled, made two repos' queues read as one lease changing hands
//!   (2026-12-05).
//!
//! [`Integrator::own_landing`]: crate::Integrator::own_landing
//! [`Limits::stall`]: super::Limits::stall
//! [`Limits::entry_timeout`]: super::Limits::entry_timeout

use super::watchdog::{Renewing, Watch, RENEWAL_STALL};
use super::{ClaimState, MergeEntry, Processor, POLL};
use crate::error::QueueError;
use crate::lease::Ownership;
use crate::live::Stage;
use std::time::Duration;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;

/// How often a processor renews its lease while a run goes on.
const RENEW: Duration = Duration::from_secs(60);
/// How often the processor looks at whether its run still moves.
const WATCH: Duration = Duration::from_secs(15);

impl Processor {
    /// Wait until this queue holds the landing lease. `false` when
    /// cancelled first.
    pub(super) async fn wait_for_landing(&self, cancel: &CancellationToken) -> bool {
        let repo = self.queue.inner.repo.top.display();
        let mut said: Option<Ownership> = None;
        loop {
            let renewing = Renewing::start(&self.queue.inner.renewals);
            let ownership = self.queue.inner.integrator.own_landing().await;
            drop(renewing);
            self.queue.note_claim(claim_of(&ownership));
            if ownership == Ownership::Owned {
                if said.is_some() {
                    tracing::info!(%repo, "This merge queue holds the landing lease now");
                }
                return true;
            }
            if said
                .as_ref()
                .is_none_or(|said| !same_holder(said, &ownership))
            {
                tracing::info!(
                    %repo,
                    holder = holder_of(&ownership),
                    ?ownership,
                    "Another merge queue lands for this repo; waiting"
                );
                said = Some(ownership);
            }
            tokio::select! {
                () = cancel.cancelled() => return false,
                () = self.queue.inner.lease_freed.notified() => {}
                () = tokio::time::sleep(POLL) => {}
            }
        }
    }

    /// [`Processor::process_step`], renewing the lease every [`RENEW`]
    /// while it runs.
    ///
    /// # Errors
    /// The queue can't be saved, or the run was cut off
    /// ([`QueueError::Stalled`]).
    pub(super) async fn step_renewing(&self) -> Result<Option<Vec<MergeEntry>>, QueueError> {
        let stall = self.queue.inner.limits.stall;
        let watch = WATCH.min(stall / 4).max(Duration::from_millis(1));
        self.step_renewing_every(RENEW, watch).await
    }

    /// [`Processor::process_step`], renewing the lease every `every` and
    /// looking every `watch` at whether the run still moves, beside it:
    /// all are polled at once, so a renewal waiting for the run's landing
    /// push never keeps that push from finishing.
    pub(super) async fn step_renewing_every(
        &self,
        every: Duration,
        watch: Duration,
    ) -> Result<Option<Vec<MergeEntry>>, QueueError> {
        let renewals = &self.queue.inner.renewals;
        let step = self.process_step();
        let renewing = self.keep_renewing(every, renewals);
        let stalled = self.stalled(watch, renewals);
        tokio::pin!(step, renewing, stalled);
        tokio::select! {
            done = &mut step => done,
            why = &mut stalled => {
                tracing::error!(%why, "The merge queue's run stopped moving; cutting it off");
                Err(QueueError::Stalled(why))
            }
            // Renewing never ends; should it, the run still finishes.
            () = &mut renewing => step.await,
        }
    }

    /// Renew the lease every `every`, from one period on: it was just
    /// claimed; each renewal marked on `renewals` while it waits. Never
    /// returns.
    async fn keep_renewing(&self, every: Duration, renewals: &Watch) {
        let mut renew = tokio::time::interval(every);
        renew.set_missed_tick_behavior(MissedTickBehavior::Delay);
        renew.tick().await;
        loop {
            renew.tick().await;
            let renewing = Renewing::start(renewals);
            let ownership = self.queue.inner.integrator.own_landing().await;
            drop(renewing);
            if ownership != Ownership::Owned {
                tracing::warn!(
                    repo = %self.queue.inner.repo.top.display(),
                    ?ownership,
                    "Could not renew the landing lease; this run lands nothing"
                );
            }
        }
    }

    /// Ends, saying why, once the run has stayed past [`Limits::stall`]
    /// in a step other than its checks, or one of its lease renewals on
    /// `renewals` has waited past [`RENEWAL_STALL`]; looks every `watch`.
    ///
    /// [`Limits::stall`]: super::Limits::stall
    async fn stalled(&self, watch: Duration, renewals: &Watch) -> String {
        let limit = self.queue.inner.limits.stall;
        let mut look = tokio::time::interval(watch);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            look.tick().await;
            let waited = renewals.pending_for(tokio::time::Instant::now());
            if waited >= RENEWAL_STALL {
                return format!(
                    "its lease renewal waited {} min for the lease's lock",
                    waited.as_secs() / 60
                );
            }
            let Some((stage, for_how_long)) = self.queue.inner.feed.phase() else {
                continue;
            };
            if matches!(stage, Some(Stage::Build | Stage::Test)) || for_how_long < limit {
                continue;
            }
            let step = stage.map_or("starting", Stage::label);
            return format!(
                "it stayed in its {step} step for {} min",
                for_how_long.as_secs() / 60
            );
        }
    }
}

/// Whether `a` and `b` name the same holder of the lease: a renewal moves
/// [`Ownership::HeldBy`]'s `until` once a minute, which is not news, so
/// the waiting line is logged once per holder, not once per renewal (the
/// "flapping" of 2026-12-05 was two repos' renewals logged unlabelled).
/// What `ownership` keeps the loop at: a step comes next when it is
/// owned.
fn claim_of(ownership: &Ownership) -> ClaimState {
    match ownership {
        Ownership::Owned => ClaimState::Stepping,
        Ownership::HeldBy { owner, until } => ClaimState::LeaseHeld {
            holder: owner.clone(),
            until: *until,
        },
        Ownership::Unknown(error) => ClaimState::LeaseUnknown {
            error: error.clone(),
        },
        Ownership::Standby => ClaimState::Standby,
    }
}

fn same_holder(a: &Ownership, b: &Ownership) -> bool {
    match (a, b) {
        (Ownership::HeldBy { owner: a, .. }, Ownership::HeldBy { owner: b, .. }) => a == b,
        (Ownership::Unknown(_), Ownership::Unknown(_)) => true,
        _ => a == b,
    }
}

/// Who holds the lease, as the waiting line names it.
fn holder_of(ownership: &Ownership) -> &str {
    match ownership {
        Ownership::HeldBy { owner, .. } => owner,
        Ownership::Owned => "this queue",
        Ownership::Unknown(_) => "unknown",
        Ownership::Standby => "nobody",
    }
}

#[cfg(test)]
mod tests;
