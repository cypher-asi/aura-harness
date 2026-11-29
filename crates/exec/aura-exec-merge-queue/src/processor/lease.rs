//! The processor and the landing lease ([`crate::lease`]): it lands only
//! while its integrator holds the lease, and keeps renewing it while a
//! run takes long.
//!
//! Without a lease ([`Integrator::own_landing`]'s default) every check
//! passes at once and the processor works as it always did.
//!
//! [`Integrator::own_landing`]: crate::Integrator::own_landing

use super::{MergeEntry, Processor, POLL};
use crate::error::QueueError;
use crate::lease::Ownership;
use std::time::Duration;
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
        let step = self.process_step();
        tokio::pin!(step);
        let mut renew = tokio::time::interval(RENEW);
        // The first tick is now, and the lease was just claimed.
        renew.tick().await;
        loop {
            tokio::select! {
                done = &mut step => return done,
                _ = renew.tick() => {
                    let ownership = self.queue.inner.integrator.own_landing().await;
                    if ownership != Ownership::Owned {
                        tracing::warn!(?ownership, "Could not renew the landing lease; this run lands nothing");
                    }
                }
            }
        }
    }
}
