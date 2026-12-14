//! Explicit desktop handoff. Preparation cannot land; Git, not the HTTP
//! response or placement preference, commits the change of owner.
use super::{lock, start::repo_of, status, CloudHub, PollJob, RunnerHook};
use aura_config::MachineSize;
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::queue_runner::ManagedCandidate;
use aura_exec_merge_queue::lease::LeaseRecord;
use aura_exec_merge_queue::runner::{RunnerApi, RunnerError, RunnerPage};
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

// A page is fenced by ManagedCandidate to its process, repository and epoch.
// Git independently confirms that this fence still owns the queue.
struct Attempt<'a> {
    target: &'a str,
    repo: &'a RepoRef,
    generation: u64,
    epoch: u64,
}

fn ready(
    page: Result<RunnerPage, RunnerError>,
    owner: &str,
    epoch: u64,
    current: Option<&LeaseRecord>,
) -> Result<(), String> {
    let page = page.map_err(|e| format!("runner page unavailable: {e}"))?;
    if page.drained || page.owner != owner || page.repository_id.is_none() {
        return Err("runner page drained or mismatched".into());
    }
    if !current.is_some_and(|r| {
        r.owner == owner && r.epoch == epoch && epoch > 0 && r.expires_at > chrono::Utc::now()
    }) {
        return Err("managed runner lease changed or expired".into());
    }
    Ok(())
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
        let epoch = self.transfer(&local, &peer).await?;
        let attempt = Attempt {
            target: &target,
            repo: &repo,
            generation,
            epoch,
        };
        self.publish_candidate(cloud, job, peer, &attempt)
            .await
            .map_err(|why| {
                format!(
                    "Git lease transferred; readiness unconfirmed: {why}; do not repeat transfer"
                )
            })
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
        let attempt = Attempt {
            target: &target,
            repo,
            generation,
            epoch: local.epoch,
        };
        let peer = cloud
            .resume_candidate(repo, &target, local)
            .await
            .map_err(|e| format!("existing managed owner; readiness unconfirmed: {e}"))?;
        self.publish_candidate(cloud, job, peer, &attempt)
            .await
            .map_err(|why| format!("existing managed owner; readiness unconfirmed: {why}"))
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

    async fn transfer(&self, local: &LeaseRecord, peer: &ManagedCandidate) -> Result<u64, String> {
        let owner = format!("runner:{}", peer.name);
        // Drain and the submission lock prevent any step between the CAS
        // and installing the link. A lost reply cannot authorize a second
        // writer; only restore local admission on a confirmed local lease.
        self.close_for_transfer(local.epoch);
        match self.lease.transfer_to(local.epoch, &owner).await {
            Ok(record) => Ok(record.epoch),
            Err(error) => {
                let current = self.lease.peek().await.ok().flatten();
                self.resolve_transfer(local, &owner, current.as_ref(), &error.to_string())
            }
        }
    }

    fn close_for_transfer(&self, epoch: u64) {
        *lock(&self.transferring) = Some(epoch);
        self.gate.store(false, Ordering::SeqCst);
    }

    // Stop and local placement must not bypass an unresolved CAS. A later
    // readback can still prove that the original desktop lease survived.
    pub(super) async fn unresolved_transfer(&self) -> bool {
        let pending = *lock(&self.transferring);
        let Some(epoch) = pending else { return false };
        if let Ok(Some(record)) = self.lease.peek().await {
            if record.owner == self.lease.owner()
                && record.epoch == epoch
                && record.expires_at > chrono::Utc::now()
            {
                *lock(&self.transferring) = None;
                self.open_gate();
                return false;
            }
        }
        true
    }

    fn resolve_transfer(
        &self,
        local: &LeaseRecord,
        owner: &str,
        current: Option<&LeaseRecord>,
        error: &str,
    ) -> Result<u64, String> {
        if let Some(record) = current {
            if record.owner == local.owner
                && record.epoch == local.epoch
                && record.expires_at > chrono::Utc::now()
            {
                *lock(&self.transferring) = None;
                self.open_gate();
                return Err(format!("local lease retained: {error}"));
            }
            if record.owner == owner && Some(record.epoch) == local.epoch.checked_add(1) {
                return Ok(record.epoch);
            }
        }
        Err(format!(
            "lease transfer unconfirmed; do not repeat transfer; inspect Git ownership: {error}"
        ))
    }

    async fn publish_candidate(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        peer: ManagedCandidate,
        attempt: &Attempt<'_>,
    ) -> Result<(), String> {
        let mut slot = self.link.write().await;
        if slot.is_some() {
            return Err("a runner is already linked".into());
        }
        self.confirm_peer(
            job,
            attempt,
            &format!("runner:{}", peer.name),
            peer.page(0).await,
        )
        .await?;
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
        *lock(&self.transferring) = None;
        self.resume.notify_one();
        Ok(())
    }

    async fn confirm_peer(
        &self,
        job: &PollJob,
        attempt: &Attempt<'_>,
        owner: &str,
        page: Result<RunnerPage, RunnerError>,
    ) -> Result<(), String> {
        let current = self.lease.peek().await.map_err(|e| e.to_string())?;
        if repo_of(job).await.as_ref() != Some(attempt.repo)
            || job.quit.is_cancelled()
            || job.target.target() != attempt.target
            || self.stop_generation.load(Ordering::SeqCst) != attempt.generation
        {
            return Err("queue changed or switch cancelled".into());
        }
        ready(page, owner, attempt.epoch, current.as_ref())
    }

    pub(super) async fn verify_link(
        &self,
        job: &PollJob,
        link: &super::RunnerLink,
    ) -> Result<(), String> {
        let generation = self.stop_generation.load(Ordering::SeqCst);
        let target = job.target.target();
        let repo = repo_of(job).await.ok_or("missing GitHub origin")?;
        let machine = lock(&self.status)
            .machine()
            .ok_or("missing linked machine")?;
        let owner = format!("runner:{machine}");
        let lease = self
            .lease
            .peek()
            .await
            .map_err(|e| e.to_string())?
            .filter(|r| r.owner == owner && r.expires_at > chrono::Utc::now())
            .ok_or("linked runner does not own a live lease")?;
        let attempt = Attempt {
            target: &target,
            repo: &repo,
            generation,
            epoch: lease.epoch,
        };
        self.confirm_peer(job, &attempt, &owner, link.probe().await)
            .await?;
        if link.is_stopped() {
            return Err("linked runner stopped".into());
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
        let attempt = Attempt {
            target,
            repo,
            generation: self.stop_generation.load(Ordering::SeqCst),
            epoch: lease.epoch,
        };
        let peer = cloud
            .resume_candidate(repo, target, lease)
            .await
            .map_err(|e| e.to_string())?;
        let mut slot = self.link.write().await;
        self.confirm_peer(job, &attempt, &lease.owner, peer.page(0).await)
            .await?;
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
mod tests;
