//! Explicit managed handover. Ordinary reconnect never allocates a candidate.
use super::{required_binding, CloudHub, CloudResult, ManagedCandidate, RepoRef};
use crate::managed::candidate::refused;
use aura_exec_merge_queue::lease::LeaseRecord;

impl CloudHub {
    /// A grant-backed hub can read the Git lease using a repository-scoped
    /// credential. It never receives a landing token from this path.
    ///
    /// # Errors
    /// Refuses a desktop connection, missing broker, or changed repository.
    pub async fn runner_lease_token(
        &self,
        repo: &RepoRef,
    ) -> CloudResult<aura_exec_merge_queue::credentials::GitToken> {
        if !self.grant_backed() {
            return Err(refused());
        }
        self.repo_sync().lease_read_token(repo).await
    }

    /// Prepare a distinct, non-writing runner for a later lease transfer.
    ///
    /// # Errors
    /// Requires a signed-in managed fleet, a verified repository and an
    /// attested candidate without a lease.
    pub async fn prepare_candidate(
        &self,
        repo: &RepoRef,
        target: &str,
    ) -> CloudResult<ManagedCandidate> {
        self.managed_candidate(repo, target, None).await
    }

    /// Probe the current owner and verify its live lease and undrained
    /// page in one read. This does not prepare, stage or refresh the runner.
    ///
    /// # Errors
    /// Refuses missing bindings, changed accounts or a different live lease.
    pub async fn resume_candidate(
        &self,
        repo: &RepoRef,
        target: &str,
        lease: &LeaseRecord,
    ) -> CloudResult<ManagedCandidate> {
        self.managed_candidate(repo, target, Some(lease)).await
    }

    async fn managed_candidate(
        &self,
        repo: &RepoRef,
        target: &str,
        lease: Option<&LeaseRecord>,
    ) -> CloudResult<ManagedCandidate> {
        let provider = self.managed.as_ref().ok_or_else(refused)?;
        let caller = provider.queue_caller()?;
        let binding = required_binding(&self.repo_sync(), repo).await?;
        ManagedCandidate::open(
            provider,
            &caller,
            &repo.full_name(),
            binding.id,
            target,
            lease,
        )
        .await
    }
}
