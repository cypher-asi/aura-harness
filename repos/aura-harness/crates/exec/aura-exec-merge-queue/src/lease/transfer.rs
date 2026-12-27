//! An explicit handoff changes owner and epoch in one swap, without a
//! released lease that another queue could take in between.

use super::{Held, LeaseRecord, Ownership, RemoteLease, LEASE_REF};
use crate::QueueError;
use chrono::{DateTime, Utc};

impl RemoteLease {
    pub(crate) fn with_transfer_epoch(mut self, epoch: u64) -> Result<Self, QueueError> {
        if !runner_name(&self.owner) || epoch == 0 || self.times.ttl <= chrono::Duration::zero() {
            return Err(QueueError::Lease(
                "standby requires a runner:<name>, positive epoch and positive lease lifetime"
                    .into(),
            ));
        }
        self.transfer_epoch = Some(epoch);
        Ok(self)
    }

    pub(crate) fn transfer_epoch(&self) -> Option<u64> {
        self.transfer_epoch
    }

    /// Only an explicit assignment can admit a candidate. Ordinary
    /// queues can take over expired leases or reclaim after a restart.
    pub(super) fn next_epoch(
        &self,
        current: Option<&Held>,
        holding: bool,
        now: DateTime<Utc>,
    ) -> Result<u64, Ownership> {
        let held_by = |found: &Held| Ownership::HeldBy {
            owner: found.record.owner.clone(),
            until: found.record.expires_at,
        };
        if let Some(epoch) = self.transfer_epoch {
            return match current {
                Some(found) if now < found.record.expires_at => {
                    if found.record.owner == self.owner && found.record.epoch == epoch {
                        Ok(epoch)
                    } else {
                        Err(held_by(found))
                    }
                }
                _ => Err(Ownership::Standby),
            };
        }
        match current {
            // A hub whose gate is shut lets go of the lease an earlier
            // run of it held (`stale.rs`), but renews one it still holds.
            Some(found)
                if found.record.owner == self.owner
                    && (self.may_take() || (holding && now < found.record.expires_at)) =>
            {
                Ok(found.record.epoch)
            }
            Some(found)
                if found.record.owner != self.owner
                    && now < found.record.expires_at + self.times.skew =>
            {
                Err(held_by(found))
            }
            _ if !self.may_take() => Err(Ownership::Standby),
            None => Ok(1),
            Some(found) => Ok(found.record.epoch + 1),
        }
    }

    /// Give this queue's live lease to `successor` at `expected_epoch + 1`.
    /// Wait for a landing in flight, then fence on the SHA we actually
    /// hold, not a lease another process may hold under the same name.
    ///
    /// # Errors
    /// Invalid successor, missing, expired or changed lease, or git error.
    /// After a lost push reply the transfer may have happened: reconcile
    /// with the remote before taking further action.
    pub async fn transfer_to(
        &self,
        expected_epoch: u64,
        successor: &str,
    ) -> Result<LeaseRecord, QueueError> {
        if successor == self.owner || !runner_name(successor) {
            return Err(QueueError::Lease(
                "expected a distinct runner:<name>".into(),
            ));
        }
        let epoch = expected_epoch
            .checked_add(1)
            .ok_or_else(|| QueueError::Lease("epoch overflow".into()))?;
        let _pushing = self.pushing.lock().await;
        let mut held = self.held.lock().await;
        let current = held
            .as_ref()
            .filter(|mine| mine.record.owner == self.owner && mine.record.epoch == expected_epoch)
            .ok_or_else(|| QueueError::Lease(format!("not holding epoch {expected_epoch}")))?;
        let now = (self.clock)();
        if current.record.expires_at <= now {
            return Err(QueueError::Lease("cannot transfer an expired lease".into()));
        }
        let record = LeaseRecord {
            owner: successor.to_owned(),
            epoch,
            expires_at: now + self.times.ttl,
        };
        let sha = self.commit(&record).await?;
        if current.record.expires_at <= (self.clock)() {
            return Err(QueueError::Lease("lease expired during transfer".into()));
        }
        // Forget ownership before sending: cancellation, timeout or a lost
        // reply must not leave us acting on an uncertain lease.
        let expected = current.sha.clone();
        *held = None;
        if !self.swap(&expected, &sha).await? {
            return Err(QueueError::Lease("lease changed during transfer".into()));
        }
        Ok(record)
    }

    // Register under the same lock as claim completion. A previous claim
    // (typically seeing the hub) must not satisfy the first page request.
    pub(crate) async fn pending_transfer(
        &self,
        epoch: u64,
    ) -> Option<impl std::future::Future<Output = ()> + '_> {
        if self.transfer_epoch != Some(epoch) {
            return None;
        }
        let held = self.held.lock().await;
        held.is_none().then(|| self.claimed.notified())
    }

    /// Compare the exact held commit, including its renewal, against the
    /// remote without claiming, renewing, or racing our own push.
    pub(crate) async fn confirmed(&self) -> Result<Option<LeaseRecord>, QueueError> {
        let _pushing = self.pushing.lock().await;
        let held = self.held.lock().await;
        let Some(current) = held.as_ref() else {
            return Ok(None);
        };
        Ok(self
            .live_on_remote(current)
            .await?
            .then(|| current.record.clone()))
    }

    pub(super) async fn live_on_remote(&self, current: &Held) -> Result<bool, QueueError> {
        let listed = self
            .remote_ok(&["ls-remote", &self.remote, LEASE_REF])
            .await?;
        Ok(current.record.expires_at > (self.clock)()
            && listed
                .lines()
                .any(|line| line.split_once('\t') == Some((current.sha.as_str(), LEASE_REF))))
    }
}

fn runner_name(owner: &str) -> bool {
    owner.strip_prefix("runner:").is_some_and(|name| {
        !name.is_empty()
            && !name.contains(':')
            && !name.contains(char::is_whitespace)
            && !name.contains(char::is_control)
    })
}
