//! Git may commit the successor epoch before the guest sees it. Keep
//! the already staged client until its first page and Git agree. No new
//! candidate, process discovery, stage, transfer or local claim here.
use super::*;

#[derive(Clone)]
pub(super) struct Peer {
    pub(super) name: String,
    pub(super) api: Arc<dyn RunnerApi>,
}

impl From<ManagedCandidate> for Peer {
    fn from(peer: ManagedCandidate) -> Self {
        Self {
            name: peer.name.clone(),
            api: Arc::new(peer),
        }
    }
}

pub(in crate::event_loop::factory::runner) enum Transfer {
    Sending(u64),
    Connecting(Arc<Pending>),
}

pub(in crate::event_loop::factory::runner) struct Pending {
    peer: Peer,
    account: String,
    repo: RepoRef,
    target: String,
    generation: u64,
    epoch: u64,
}

impl RunnerHook {
    pub(super) fn await_verification(
        &self,
        peer: Peer,
        account: String,
        attempt: &Attempt<'_>,
    ) -> Peer {
        *lock(&self.transferring) = Some(Transfer::Connecting(Arc::new(Pending {
            peer: peer.clone(),
            account,
            repo: attempt.repo.clone(),
            target: attempt.target.to_owned(),
            generation: attempt.generation,
            epoch: attempt.epoch,
        })));
        peer
    }

    pub(in crate::event_loop::factory::runner) fn awaiting_verification(&self) -> bool {
        matches!(&*lock(&self.transferring), Some(Transfer::Connecting(_)))
    }

    pub(in crate::event_loop::factory::runner) fn connecting_to(
        &self,
        record: &LeaseRecord,
    ) -> bool {
        matches!(&*lock(&self.transferring), Some(Transfer::Connecting(pending))
            if record.owner.strip_prefix("runner:") == Some(pending.peer.name.as_str())
            && record.epoch == pending.epoch
            && record.expires_at > chrono::Utc::now()
            && self.stop_generation.load(Ordering::SeqCst) == pending.generation)
    }

    /// Called under the switch, desktop intent and submission locks.
    /// A stop cancels automatic retries. Only a new explicit desktop
    /// request may resume verification after that stop.
    pub(in crate::event_loop::factory::runner) async fn retry_page(
        &self,
        job: &PollJob,
        cloud: &CloudHub,
        account: Option<String>,
        requested: Option<u64>,
    ) -> Result<LeaseSeen, String> {
        let pending = match &*lock(&self.transferring) {
            Some(Transfer::Connecting(pending)) => Arc::clone(pending),
            _ => return Err("no pending runner verification".into()),
        };
        if self.follower
            || self.gate.load(Ordering::SeqCst)
            || account.as_ref() != Some(&pending.account)
        {
            return Err("desktop handoff changed; runner verification held".into());
        }
        let attempt = Attempt {
            repo: &pending.repo,
            target: &pending.target,
            generation: requested.unwrap_or(pending.generation),
            epoch: pending.epoch,
        };
        self.check_origin(job, &attempt).await?;
        let current = self.lease.peek().await.map_err(|e| e.to_string())?;
        let owner = format!("runner:{}", pending.peer.name);
        verified_lease(&owner, attempt.epoch, current.as_ref())?;
        // Recheck the process-pinned page and read Git again before linking.
        self.publish_candidate(cloud, job, pending.peer.clone(), &attempt, Attach::Switch)
            .await
    }
}

#[cfg(test)]
mod tests;
