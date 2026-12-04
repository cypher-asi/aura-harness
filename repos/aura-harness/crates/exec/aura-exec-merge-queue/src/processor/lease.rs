//! The processor and the landing lease ([`crate::lease`]): it lands only
//! while its integrator holds the lease, and keeps renewing it while a
//! run takes long.
//!
//! Without a lease ([`Integrator::own_landing`]'s default) every check
//! passes at once and the processor works as it always did.
//!
//! ## Invariants
//!
//! - A renewal never stops the run from being polled. The run's landing
//!   push ([`crate::lease::RemoteLease::push_fenced`]) holds the lease's
//!   lock until git answers, and a renewal takes the same lock. Awaited
//!   in place of the run, a renewal due during the push waited for a lock
//!   only the unpolled run could free, and the processor hung for good
//!   after main had moved (q824 on 2026-12-03). So the run and the
//!   renewals are two futures polled side by side
//!   ([`Processor::step_renewing_every`]); a renewal that waits for the
//!   push goes through once the push lets go.
//!
//! [`Integrator::own_landing`]: crate::Integrator::own_landing

use super::{MergeEntry, Processor, POLL};
use crate::error::QueueError;
use crate::lease::Ownership;
use std::time::Duration;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;

/// How often a processor renews its lease while a run goes on.
const RENEW: Duration = Duration::from_secs(60);

impl Processor {
    /// Wait until this queue holds the landing lease. `false` when
    /// cancelled first.
    pub(super) async fn wait_for_landing(&self, cancel: &CancellationToken) -> bool {
        let mut said = None;
        loop {
            let ownership = self.queue.inner.integrator.own_landing().await;
            if ownership == Ownership::Owned {
                if said.is_some() {
                    tracing::info!("This merge queue holds the landing lease now");
                }
                return true;
            }
            if said.as_ref() != Some(&ownership) {
                tracing::info!(
                    ?ownership,
                    "Another merge queue lands for this repo; waiting"
                );
                said = Some(ownership);
            }
            tokio::select! {
                () = cancel.cancelled() => return false,
                () = tokio::time::sleep(POLL) => {}
            }
        }
    }

    /// [`Processor::process_step`], renewing the lease every [`RENEW`]
    /// while it runs.
    pub(super) async fn step_renewing(&self) -> Result<Option<Vec<MergeEntry>>, QueueError> {
        self.step_renewing_every(RENEW).await
    }

    /// [`Processor::process_step`], renewing the lease every `every`
    /// beside it: both are polled at once, so a renewal waiting for the
    /// run's landing push never keeps that push from finishing.
    pub(super) async fn step_renewing_every(
        &self,
        every: Duration,
    ) -> Result<Option<Vec<MergeEntry>>, QueueError> {
        let step = self.process_step();
        let renewing = self.keep_renewing(every);
        tokio::pin!(step, renewing);
        tokio::select! {
            done = &mut step => done,
            // Renewing never ends; should it, the run still finishes.
            () = &mut renewing => step.await,
        }
    }

    /// Renew the lease every `every`, from one period on: it was just
    /// claimed. Never returns.
    async fn keep_renewing(&self, every: Duration) {
        let mut renew = tokio::time::interval(every);
        renew.set_missed_tick_behavior(MissedTickBehavior::Delay);
        renew.tick().await;
        loop {
            renew.tick().await;
            let ownership = self.queue.inner.integrator.own_landing().await;
            if ownership != Ownership::Owned {
                tracing::warn!(
                    ?ownership,
                    "Could not renew the landing lease; this run lands nothing"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
