//! Explicit desktop handoff. Preparation cannot land; Git, not the HTTP
//! response or placement preference, commits the change of owner.
use super::{lock, start::repo_of, status, CloudHub, PollJob, RunnerHook};
use aura_config::MachineSize;
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::queue_runner::ManagedCandidate;
use aura_exec_merge_queue::lease::LeaseRecord;
use aura_exec_merge_queue::{MergeStatus, QueueState, QUEUE_FILE};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(super) fn candidate_owner(owner: &str) -> bool {
    owner
        .strip_prefix("runner:aura-queue-")
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(repo, nonce)| {
            [repo, nonce].iter().all(|s| {
                s.len() == 8
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        })
}

fn checkpoint(bytes: &[u8]) -> Result<QueueState, String> {
    let journal: QueueState =
        serde_json::from_slice(bytes).map_err(|e| format!("cannot verify the local queue: {e}"))?;
    if journal.version != QueueState::default().version || matches!(journal.next_seq, 0 | u64::MAX)
    {
        return Err("unsupported queue journal or sequence".into());
    }
    if journal
        .entries
        .iter()
        .any(|e| !e.status.is_finished() && e.remote.as_deref() != Some("origin"))
    {
        return Err("push pending branches to origin before moving the queue".into());
    }
    if journal
        .entries
        .iter()
        .any(|e| e.status == MergeStatus::Running)
        || journal.hold.is_some()
        || journal.broken.is_some()
        || !journal.unsent.is_empty()
    {
        return Err(
            "finish the local run and resolve outstanding queue holds or edits before moving"
                .into(),
        );
    }
    // Keep finished heads too: a runner's intake must recognize pushes
    // the desktop already tested or rejected. Never trim to fit a request.
    Ok(journal)
}

impl RunnerHook {
    /// Called under the placement and submission locks, only by the user.
    pub(super) async fn move_managed(&self, cloud: &CloudHub, job: &PollJob) -> Result<(), String> {
        let generation = self.stop_generation.load(Ordering::SeqCst);
        let target = job.target.target();
        let repo = repo_of(job)
            .await
            .ok_or("managed runner needs a GitHub origin")?;
        let local = self
            .lease
            .peek()
            .await
            .map_err(|e| e.to_string())?
            .filter(|r| r.epoch > 0 && r.expires_at > chrono::Utc::now())
            .ok_or("waiting for a live landing lease")?;
        if candidate_owner(&local.owner) && !self.lease.holds().await {
            return self
                .recover_candidate(cloud, job, &repo, &local, generation)
                .await;
        }
        if !self.lease.holds().await
            || local.owner != self.lease.owner()
            || !self.gate.load(Ordering::SeqCst)
            || self.link.read().await.is_some()
        {
            return Err("waiting for this desktop to own the queue".into());
        }
        if !job.queue.drain_for(super::switch::DRAIN) {
            return Err("local run is finishing; retry after it drains".into());
        }
        let _reservation = job
            .queue
            .reserve_drained()
            .ok_or("local queue is not drained")?;
        let peer = self
            .stage_candidate(cloud, job, &repo, &target, &local, generation)
            .await?;
        self.transfer(&local, &peer).await?;
        self.publish_candidate(cloud, job, peer).await
    }

    async fn recover_candidate(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        repo: &RepoRef,
        local: &LeaseRecord,
        generation: u64,
    ) -> Result<(), String> {
        let target = job.target.target();
        let peer = cloud
            .resume_candidate(repo, &target, local)
            .await
            .map_err(|e| e.to_string())?;
        self.confirm_peer(job, &target, local, &peer).await?;
        if self.stop_generation.load(Ordering::SeqCst) != generation {
            return Err("cloud switch cancelled".into());
        }
        self.publish_candidate(cloud, job, peer).await
    }

    async fn stage_candidate(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        repo: &RepoRef,
        target: &str,
        local: &LeaseRecord,
        generation: u64,
    ) -> Result<ManagedCandidate, String> {
        let path = job.queue.repo().queue_dir().join(QUEUE_FILE);
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|e| format!("cannot checkpoint queue: {e}"))?;
        let journal = checkpoint(&bytes)?;
        let mut peer = cloud
            .prepare_candidate(repo, target)
            .await
            .map_err(|e| e.to_string())?;
        if self.stop_generation.load(Ordering::SeqCst) != generation || job.quit.is_cancelled() {
            return Err("cloud switch cancelled before staging".into());
        }
        peer.stage(local, &journal)
            .await
            .map_err(|e| e.to_string())?;
        if tokio::fs::read(&path).await.as_ref().ok() != Some(&bytes)
            || job.target.target() != target
            || repo_of(job).await.as_ref() != Some(repo)
            || !job.queue.drained()
            || job.quit.is_cancelled()
            || self.stop_generation.load(Ordering::SeqCst) != generation
        {
            return Err("queue or placement changed during staging; lease not transferred".into());
        }
        Ok(peer)
    }

    async fn transfer(&self, local: &LeaseRecord, peer: &ManagedCandidate) -> Result<(), String> {
        let owner = format!("runner:{}", peer.name);
        // Drain and the submission lock prevent any step between the CAS
        // and installing the link. A lost reply cannot authorize a second
        // writer; only restore local admission on a confirmed local lease.
        self.gate.store(false, Ordering::SeqCst);
        if let Err(error) = self.lease.transfer_to(local.epoch, &owner).await {
            let current = self.lease.peek().await.ok().flatten();
            if current
                .as_ref()
                .is_some_and(|r| r.owner == local.owner && r.epoch == local.epoch)
            {
                self.open_gate();
                return Err(format!("local lease retained: {error}"));
            }
            if !current
                .is_some_and(|r| r.owner == owner && Some(r.epoch) == local.epoch.checked_add(1))
            {
                return Err(format!(
                    "lease transfer unconfirmed; check ownership before retrying: {error}"
                ));
            }
        }
        Ok(())
    }

    async fn publish_candidate(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        peer: ManagedCandidate,
    ) -> Result<(), String> {
        let mut slot = self.link.write().await;
        if slot.is_some() {
            return Err("a runner is already linked".into());
        }
        self.show(status::Shown::resumed);
        *lock(&self.local) = CancellationToken::new();
        self.install_link(
            cloud,
            peer.name.clone(),
            MachineSize::S2x8,
            Arc::new(peer),
            job,
            &mut slot,
        );
        self.resume.notify_one();
        Ok(())
    }

    async fn confirm_peer(
        &self,
        job: &PollJob,
        target: &str,
        lease: &LeaseRecord,
        peer: &ManagedCandidate,
    ) -> Result<(), String> {
        if lease.owner != format!("runner:{}", peer.name)
            || self.lease.peek().await.map_err(|e| e.to_string())?.as_ref() != Some(lease)
            || job.quit.is_cancelled()
            || job.target.target() != target
            || lease.expires_at <= chrono::Utc::now()
        {
            return Err("managed runner lease changed while reconnecting".into());
        }
        Ok(())
    }

    pub(super) async fn resume_managed(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        repo: &RepoRef,
        target: &str,
        lease: &LeaseRecord,
    ) -> Result<(), String> {
        let peer = cloud
            .resume_candidate(repo, target, lease)
            .await
            .map_err(|e| e.to_string())?;
        let mut slot = self.link.write().await;
        self.confirm_peer(job, target, lease, &peer).await?;
        if !self.may_attach(slot.as_deref()) {
            return Err("managed reconnect cancelled".into());
        }
        self.install_link(
            cloud,
            peer.name.clone(),
            MachineSize::S2x8,
            Arc::new(peer),
            job,
            &mut slot,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_distinct_managed_names_and_valid_snapshots_are_accepted() {
        assert!(candidate_owner("runner:aura-queue-1234abcd-4321aaaa"));
        for value in [
            "runner:aura-queue-1234abcd",
            "hub:aura-queue-1234abcd-4321aaaa",
            "runner:aura-queue-1234abcd-zzzzzzzz",
        ] {
            assert!(!candidate_owner(value));
        }
        assert!(checkpoint(b"{}").is_err());
        assert!(checkpoint(&serde_json::to_vec(&QueueState::default()).unwrap()).is_ok());
    }
}
