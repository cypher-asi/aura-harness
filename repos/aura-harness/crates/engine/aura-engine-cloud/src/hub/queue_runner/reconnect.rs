//! No managed start, even on first connect. A grant is provisional until
//! the caller checks the authoritative Git record at link installation.
use super::{
    required_binding, runner_spec, CloudHub, CloudResult, HubBuild, RepoRef, StartedRunner,
};
use crate::managed::{reconnect::refused, ManagedProvider};
use aura_config::MachineSize;
use aura_exec_merge_queue::lease::LeaseRecord;

impl CloudHub {
    /// This hub uses the production fleet, never a local provider.
    #[must_use]
    pub fn managed_fleet(&self) -> bool {
        self.managed.is_some()
    }

    /// This hub can follow the existing writer using a scoped cloud grant.
    #[must_use]
    pub fn grant_backed(&self) -> bool {
        self.managed
            .as_ref()
            .is_some_and(|provider| provider.grant_backed())
    }

    /// Non-secret account scope for a deferred desktop transfer. Never a grant.
    #[must_use]
    pub fn runner_account(&self) -> Option<String> {
        self.managed
            .as_ref()
            .filter(|provider| !provider.grant_backed())?
            .account_base()
    }

    pub(super) async fn attach_runner(
        &self,
        provider: &ManagedProvider,
        repo: &RepoRef,
        target: &str,
    ) -> CloudResult<StartedRunner> {
        let binding = required_binding(&self.repo_sync(), repo).await?;
        let repository = repo.full_name();
        let (machine, client, fence) = provider.incumbent(&repository, binding.id, target).await?;
        let mut spec = runner_spec(&machine.name, &repository);
        spec.repository_id = Some(binding.id);
        Ok(StartedRunner {
            machine,
            client,
            spec,
            fence: Some(fence),
            size: MachineSize::S2x8,
            outdated: None,
            build: None,
            hub_build: HubBuild::Unknown,
        })
    }

    /// Recheck the account and exact unexpired remote lease before linking.
    ///
    /// # Errors
    /// Neither a legacy start nor an absent or changed lease authorizes a link.
    pub fn verify_incumbent(
        &self,
        started: &StartedRunner,
        record: Option<&LeaseRecord>,
    ) -> CloudResult<()> {
        let provider = self.managed.as_ref().ok_or_else(refused)?;
        let fence = started.fence.as_ref().ok_or_else(refused)?;
        if fence.matches(provider, record) {
            Ok(())
        } else {
            Err(refused())
        }
    }
}
