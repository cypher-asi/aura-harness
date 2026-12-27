//! Hand back locally before attempting remote cleanup.
use super::{RunnerLink, StopError};
use std::sync::atomic::Ordering;

impl RunnerLink {
    /// Stop the runner for good and take the queue back: the runner stops
    /// landing and releases the lease, the hub takes in its queue as it
    /// ended, and the hub's gate opens, so its processor takes the lease
    /// and lands from the next entry on. A runner that can't be reached
    /// is stopped all the same: its lease expires, and only then may the
    /// hub take it, so nothing lands twice. Polls end here.
    ///
    /// # Errors
    /// The runner couldn't be told (the hub takes over once its lease
    /// expires), or the hub's queue couldn't be saved.
    pub async fn stop(&self) -> Result<(), StopError> {
        self.take_local();
        let released = tokio::time::timeout(std::time::Duration::from_secs(5), self.api.release())
            .await
            .unwrap_or_else(|_| Err(crate::runner::RunnerError("release timed out".to_string())));
        let imported = match &released {
            Ok(page) => self
                .local
                .mirror(self.filled(page.entries.clone()), &page.owner, None)
                .await
                .map(|_| ()),
            Err(_) => Ok(()),
        };
        self.gate.store(true, Ordering::SeqCst);
        released.map_err(StopError::Runner)?;
        imported.map_err(StopError::Queue)?;
        self.local.wake_lease_waiter();
        Ok(())
    }

    /// Allow local landing immediately, without contacting the runner.
    /// The remote lease still fences every landing: opening this gate
    /// never steals a live runner's lease.
    pub fn take_local(&self) {
        let _change = self
            .gate_change
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.stop.cancel();
        self.stopped.store(true, Ordering::SeqCst);
        self.gate.store(true, Ordering::SeqCst);
        self.local.own_claims();
    }
    /// A late poll cannot close a gate that local handback already opened.
    pub(super) fn close_gate(&self) -> bool {
        let _change = self
            .gate_change
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.is_stopped() {
            return false;
        }
        self.gate.store(false, Ordering::SeqCst);
        true
    }
}
