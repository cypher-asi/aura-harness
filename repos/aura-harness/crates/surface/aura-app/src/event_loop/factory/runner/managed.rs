//! Explicit desktop handoff. Preparation cannot land; Git, not the HTTP
//! response or placement preference, commits the change of owner.
use super::{lock, start::repo_of, status, CloudHub, PollJob, RunnerHook};
use aura_config::MachineSize;
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::queue_runner::ManagedCandidate;
use aura_engine_cloud::BootStage;
use aura_exec_merge_queue::lease::{LeaseRecord, LeaseSeen};
use aura_exec_merge_queue::runner::{RunnerApi, RunnerError, RunnerPage};
use aura_exec_merge_queue::{MergeStatus, QueueState, QUEUE_FILE};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

mod recovery;
use recovery::Peer;
pub(super) use recovery::Transfer;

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

fn verify_page(page: Result<RunnerPage, RunnerError>, owner: &str) -> Result<(), String> {
    let page = page.map_err(|e| format!("runner page unavailable: {e}"))?;
    if page.drained || page.owner != owner || page.repository_id.is_none() {
        return Err("runner page drained or mismatched".into());
    }
    Ok(())
}

fn verified_lease(
    owner: &str,
    epoch: u64,
    current: Option<&LeaseRecord>,
) -> Result<LeaseSeen, String> {
    let record = current
        .filter(|r| {
            r.owner == owner && r.epoch == epoch && epoch > 0 && r.expires_at > chrono::Utc::now()
        })
        .ok_or("managed runner lease changed or expired")?;
    Ok(LeaseSeen::Live {
        owner: record.owner.clone(),
        until: record.expires_at,
    })
}

impl RunnerHook {
    /// Called under the placement and submission locks, only by the user.
    pub(super) async fn move_managed(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        generation: u64,
        slot: &super::intent::Slot,
        pending: Option<&super::intent::Intent>,
        progress: &mut super::Progress,
    ) -> Result<LeaseSeen, String> {
        progress.waiting("Checking the Git queue owner", None);
        let target = job.target.target();
        let repo = repo_of(job)
            .await
            .ok_or("managed runner needs a GitHub origin")?;
        let record = self.lease.peek().await.map_err(|e| e.to_string())?;
        let now = chrono::Utc::now();
        if pending.is_none()
            && record.as_ref().is_none_or(|r| {
                r.owner.starts_with("hub:")
                    && (r.owner != self.lease.owner() || r.expires_at <= now || r.epoch == 0)
            })
        {
            if job.quit.is_cancelled() || generation != self.stop_generation.load(Ordering::SeqCst)
            {
                return Err("cloud switch cancelled".into());
            }
            return self.defer(slot, cloud.runner_account(), repo, target).await;
        }
        let local = record
            .filter(|r| r.epoch > 0 && r.expires_at > now)
            .ok_or("waiting for a live landing lease")?;
        let attempt = Attempt {
            target: &target,
            repo: &repo,
            generation,
            epoch: local.epoch,
        };
        if pending.is_none() && candidate_owner(&local.owner) {
            // The owner has already moved. Follow it even if the first
            // probe fails, just as on desktop restart. Never stage again.
            self.check_switch(job, &attempt)?;
            self.follow_owner();
            progress.step(BootStage::Readiness, "Verifying the existing cloud runner");
            return self
                .resume_peer(cloud, job, &attempt, &local)
                .await
                .map_err(|why| format!("Retrying the cloud connection. {why}"));
        }
        self.transfer_drained(
            cloud,
            job,
            attempt,
            &local,
            pending.map(|intent| (slot, intent)),
            progress,
        )
        .await
    }

    async fn transfer_drained(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        mut attempt: Attempt<'_>,
        local: &LeaseRecord,
        pending: Option<(&super::intent::Slot, &super::intent::Intent)>,
        progress: &mut super::Progress,
    ) -> Result<LeaseSeen, String> {
        if local.owner != self.lease.owner()
            || !self.lease.holds().await
            || !self.gate.load(Ordering::SeqCst)
            || self.link.read().await.is_some()
        {
            return Err("waiting for this desktop to own the queue".into());
        }
        // The desktop handover already drained the queue. Pin that drain through CAS.
        let _reservation = job
            .queue
            .reserve_drained()
            .ok_or("local queue is not drained")?;
        self.check_switch(job, &attempt)?;
        let account = cloud
            .runner_account()
            .ok_or("no signed-in managed account")?;
        if let Some((slot, intent)) = pending {
            if !intent.matches(&account, attempt.repo, attempt.target, chrono::Utc::now()) {
                return Err("desktop handoff expired or destination changed".into());
            }
            slot.clear().await?;
        }
        progress.step(
            BootStage::Create,
            "Reading the queue before starting the runner",
        );
        let peer = self
            .stage_candidate(cloud, job, &attempt, local, progress)
            .await?;
        if cloud.runner_account().as_ref() != Some(&account) {
            return Err("managed account changed during staging; lease not transferred".into());
        }
        progress.step(
            BootStage::QueueTransfer,
            "Transferring queue ownership in Git",
        );
        attempt.epoch = self.transfer(local, &peer.name).await?;
        let peer = self.await_verification(peer.into(), account, &attempt);
        progress.step(BootStage::Readiness, "Verifying the runner and its queue");
        self.publish_staged(cloud, job, peer, &attempt)
            .await
            .inspect_err(|why| tracing::warn!(%why, "Waiting for the cloud runner after transfer"))
    }

    async fn stage_candidate(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        attempt: &Attempt<'_>,
        local: &LeaseRecord,
        progress: &super::Progress,
    ) -> Result<ManagedCandidate, String> {
        let path = job.queue.repo().queue_dir().join(QUEUE_FILE);
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|e| format!("cannot checkpoint queue: {e}"))?;
        let journal = checkpoint(&bytes)?;
        self.check_switch(job, attempt)?;
        progress.waiting("Starting the cloud runner from the verified release", None);
        let mut peer = cloud
            .prepare_candidate(attempt.repo, attempt.target)
            .await
            .map_err(|e| format!("cannot prepare runner: {e}"))?;
        self.check_switch(job, attempt)?;
        progress.waiting("Verifying the queue on the runner", None);
        peer.stage(local, &journal)
            .await
            .map_err(|e| format!("lease not transferred; {e}"))?;
        if tokio::fs::read(&path)
            .await
            .map_err(|e| format!("cannot recheck queue before transfer: {e}"))?
            != bytes
        {
            return Err("queue changed during staging; lease not transferred".into());
        }
        self.check_origin(job, attempt).await?;
        Ok(peer)
    }

    fn check_switch(&self, job: &PollJob, attempt: &Attempt<'_>) -> Result<(), String> {
        if job.quit.is_cancelled()
            || self.stop_generation.load(Ordering::SeqCst) != attempt.generation
        {
            return Err("cloud switch cancelled".into());
        }
        if job.target.target() != attempt.target {
            return Err("queue target changed".into());
        }
        Ok(())
    }

    async fn check_origin(&self, job: &PollJob, attempt: &Attempt<'_>) -> Result<(), String> {
        if repo_of(job).await.as_ref() != Some(attempt.repo) {
            return Err("GitHub origin changed or unavailable".into());
        }
        self.check_switch(job, attempt)
    }

    pub(super) async fn transfer(&self, local: &LeaseRecord, name: &str) -> Result<u64, String> {
        let owner = format!("runner:{name}");
        // Drain and the submission lock prevent any step between the CAS
        // and installing the link. A lost reply cannot authorize a second
        // writer; only restore local admission on a confirmed local lease.
        self.close_for_transfer(local.epoch);
        match self.lease.transfer_to(local.epoch, &owner).await {
            Ok(record) => Ok(record.epoch),
            Err(error) => {
                let current = self.lease.peek().await.map_err(|read| {
                    format!("lease transfer unconfirmed; do not repeat transfer; Git transfer: {error}; readback: {read}")
                })?;
                tracing::warn!(%error, "Git transfer failed; resolving from lease readback");
                self.resolve_transfer(local, &owner, current.as_ref(), &error.to_string())
            }
        }
    }

    fn close_for_transfer(&self, epoch: u64) {
        *lock(&self.transferring) = Some(Transfer::Sending(epoch));
        self.gate.store(false, Ordering::SeqCst);
    }

    // Stop and local placement must not bypass an unresolved CAS. A later
    // readback can still prove that the original desktop lease survived.
    pub(super) async fn unresolved_transfer(&self) -> bool {
        let epoch = match &*lock(&self.transferring) {
            None => return false,
            Some(Transfer::Connecting(_)) => return true,
            Some(Transfer::Sending(epoch)) => *epoch,
        };
        match self.lease.peek().await {
            Ok(Some(record))
                if record.owner == self.lease.owner()
                    && record.epoch == epoch
                    && record.expires_at > chrono::Utc::now() =>
            {
                *lock(&self.transferring) = None;
                self.open_gate();
                return false;
            }
            Err(error) => tracing::warn!(%error, "Cannot reconcile pending Git transfer"),
            Ok(_) => {}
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

    // Only a new transfer needs a pinned first page. A reconnect has
    // already read and verified that page in the managed probe.
    async fn publish_staged(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        peer: Peer,
        attempt: &Attempt<'_>,
    ) -> Result<LeaseSeen, String> {
        verify_page(peer.api.page(0).await, &format!("runner:{}", peer.name))?;
        self.link_verified(cloud, job, peer, attempt).await
    }

    pub(super) fn follow_owner(&self) {
        self.gate.store(false, Ordering::SeqCst);
        if self.local_token().is_cancelled() {
            *lock(&self.local) = CancellationToken::new();
            self.show(status::Shown::resumed);
            self.resume.notify_one();
        }
    }

    async fn link_verified(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        peer: Peer,
        attempt: &Attempt<'_>,
    ) -> Result<LeaseSeen, String> {
        let mut slot = self.link.write().await;
        if slot.is_some() {
            return Err("a runner is already linked".into());
        }
        let seen = self
            .confirm_lease(job, attempt, &format!("runner:{}", peer.name))
            .await?;
        if self.awaiting_verification() {
            self.follow_owner();
        } else if !self.may_attach(slot.as_deref()) {
            return Err("managed reconnect cancelled".into());
        }
        self.install_link(
            cloud,
            peer.name,
            MachineSize::S2x8,
            peer.api,
            job,
            &mut slot,
        );
        *lock(&self.transferring) = None;
        Ok(seen)
    }

    async fn confirm_lease(
        &self,
        job: &PollJob,
        attempt: &Attempt<'_>,
        owner: &str,
    ) -> Result<LeaseSeen, String> {
        let current = self.lease.peek().await.map_err(|e| e.to_string())?;
        self.check_origin(job, attempt).await?;
        verified_lease(owner, attempt.epoch, current.as_ref())
    }

    pub(super) async fn verify_link(
        &self,
        job: &PollJob,
        link: &super::RunnerLink,
        generation: u64,
    ) -> Result<LeaseSeen, String> {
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
        verify_page(link.probe().await, &owner)?;
        let seen = self.confirm_lease(job, &attempt, &owner).await?;
        if link.is_stopped() {
            return Err("linked runner stopped".into());
        }
        Ok(seen)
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
        let seen = self.resume_peer(cloud, job, &attempt, lease).await?;
        if !self.follower {
            self.connected(job, seen).await?;
        }
        Ok(())
    }

    async fn resume_peer(
        &self,
        cloud: &CloudHub,
        job: &PollJob,
        attempt: &Attempt<'_>,
        lease: &LeaseRecord,
    ) -> Result<LeaseSeen, String> {
        self.check_switch(job, attempt)?;
        let peer = cloud
            .resume_candidate(attempt.repo, attempt.target, lease)
            .await
            .map_err(|e| e.to_string())?;
        self.link_verified(cloud, job, peer.into(), attempt).await
    }
}

#[cfg(test)]
mod tests;
