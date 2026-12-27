//! A stale landing lease released by hand ([`MergeQueue::release_lease`]):
//! judged, released on the remote, recorded with who and why, and the
//! processor woken so the next run starts at once.
//!
//! ## Invariants
//!
//! - The judgement ([`crate::lease::release_verdict`]) and the release
//!   are of the same record: one renewed or taken in between is refused
//!   ([`Released::Changed`]), never released.
//! - A refused release changes nothing, on the remote or in the queue.
//! - A release that landed on the remote is reported as done even when
//!   its record can't be saved (logged): the lease is free either way,
//!   and saying it failed would invite a second release.
//! - The processor's wait for the lease is woken by its own notify
//!   (`lease_freed`), not the queue's `wake`, so nothing else adds
//!   claims of the lease.

use super::{MergeQueue, QueueEvent};
use crate::entry::{EntryId, MergeStatus};
use crate::error::QueueError;
use crate::lease::{release_verdict, LeaseState, Released, RemoteLease};
use crate::state::{LeaseRelease, Refused};

impl MergeQueue {
    pub(crate) fn wake_lease_waiter(&self) {
        self.inner.lease_freed.notify_one();
    }

    /// Release `lease`'s landing lease when its holder stopped renewing
    /// it, asked by `by` for `reason`: the release made, or why not. The
    /// processor waiting for the lease claims it at once.
    ///
    /// # Errors
    /// The remote couldn't be read or written.
    pub async fn release_lease(
        &self,
        lease: &RemoteLease,
        by: &str,
        reason: &str,
    ) -> Result<Result<LeaseRelease, Refused>, QueueError> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Ok(Err(Refused("say why in `reason`".to_string())));
        }
        let now = lease.now();
        let found = lease.peek().await?;
        let state = found
            .as_ref()
            .map(|record| LeaseState::of(record, lease.times(), now));
        let testing = self.testing().await;
        let state = match release_verdict(state.as_ref(), &testing, now) {
            Ok(state) => state,
            Err(refused) => return Ok(Err(refused)),
        };
        if let Released::Changed(now_found) = lease.release_stale(&state.record).await? {
            return Ok(Err(changed(now_found.as_ref())));
        }
        Ok(Ok(self.record_release(state, by, reason, now).await))
    }

    /// Explicit coordinator takeover from the exact desktop revision
    /// inspected by the operator. Ordinary release stays stale-only.
    ///
    /// # Errors
    /// The revision changed, takeover is forbidden, or Git failed.
    pub async fn force_desktop_takeover(
        &self,
        lease: &RemoteLease,
        expected: &str,
        by: &str,
        reason: &str,
    ) -> Result<LeaseRelease, QueueError> {
        if reason.trim().is_empty() {
            return Err(QueueError::Lease("a takeover requires a reason".into()));
        }
        let record = lease.take_from_desktop(expected).await?;
        let now = lease.now();
        let state = LeaseState::of(&record, lease.times(), now);
        let reason = format!("forced desktop takeover: {}", reason.trim());
        Ok(self.record_release(&state, by, &reason, now).await)
    }

    async fn record_release(
        &self,
        state: &LeaseState,
        by: &str,
        reason: &str,
        now: chrono::DateTime<chrono::Utc>,
    ) -> LeaseRelease {
        let release = LeaseRelease {
            by: by.to_string(),
            reason: reason.to_string(),
            at: now,
            holder: state.record.owner.clone(),
            epoch: state.record.epoch,
            renewed_at: state.renewed_at,
            expires_at: state.record.expires_at,
        };
        let kept = release.clone();
        if let Err(error) = self.change(move |s| s.note_lease_release(kept)).await {
            tracing::error!(%error, "Released the landing lease, but could not record it");
        }
        self.announce(QueueEvent::Changed);
        self.inner.lease_freed.notify_one();
        release
    }

    /// The entries under test, as the queue file has them now.
    async fn testing(&self) -> Vec<EntryId> {
        self.entries()
            .await
            .into_iter()
            .filter(|entry| entry.status == MergeStatus::Running)
            .map(|entry| entry.id)
            .collect()
    }
}

/// Why a release found the lease other than judged: `now` on the remote.
fn changed(now: Option<&crate::lease::LeaseRecord>) -> Refused {
    let what = now.map_or_else(
        || "there is none now".to_string(),
        |record| format!("it is {}'s, epoch {}, now", record.owner, record.epoch),
    );
    Refused(format!(
        "the lease changed while it was being released ({what}): nothing was released; \
         read queue_lease again"
    ))
}
