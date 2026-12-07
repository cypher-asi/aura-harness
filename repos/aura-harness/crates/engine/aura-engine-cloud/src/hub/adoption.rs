//! Restore persisted placements without treating a provider outage as deletion.

use super::{CloudHub, PlacedAgent};
use crate::github::BotIdentity;
use crate::repos::RepoSync;
use crate::{boxd, BootReporter, BootStage, CloudResult};

impl CloudHub {
    async fn restore_placement(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
        boot: &BootReporter,
    ) -> bool {
        match self.adopt_placed(hex, agent, repos, identity, boot).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                boot.log(
                    BootStage::Connect,
                    true,
                    format!("{} is gone; {} runs here again", agent.machine, agent.name),
                );
                self.placements.lock().agents.remove(hex);
                self.forget_quiet(hex);
            }
            Err(err) => {
                tracing::warn!(agent = %hex, machine = %agent.machine, error = %err, "could not reclaim machine; keeping placement");
                boot.log(
                    BootStage::Connect,
                    true,
                    format!("keeping {} for retry: {err}", agent.machine),
                );
                return false;
            }
        }
        true
    }

    async fn adopt_git_claim(
        &self,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
    ) -> CloudResult<Option<aura_core_protocol::cloud::GitClaim>> {
        let canonical = match &agent.repo {
            Some(repo) => Some(
                repos
                    .binding(repo)
                    .await?
                    .map_or_else(|| repo.clone(), |b| b.canonical),
            ),
            None => None,
        };
        let mut git = Self::git_claim(
            agent.branch.as_deref(),
            canonical.as_ref(),
            agent.repo.as_ref().map(|repo| repos.secret_name(repo)),
            identity,
        );
        self.add_commit_credit(&mut git, agent.code.as_deref(), identity);
        Ok(git)
    }

    /// Retry an unreachable machine without losing its placement or turn.
    /// Shutdown interrupts both the provider call and the retry delay.
    pub(super) async fn reconnect_placed(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
        boot: &BootReporter,
    ) -> bool {
        let Ok(agent_id) = aura_core_types::AgentId::from_hex(hex) else {
            return true;
        };
        let local = self.fallback_token(agent_id);
        loop {
            let resolved = tokio::select! {
                biased;
                () = local.cancelled() => return true,
                () = self.stop.cancelled() => return false,
                resolved = self.restore_placement(hex, agent, repos, identity, boot) => resolved,
            };
            if resolved {
                return true;
            }
            tokio::select! {
                () = self.stop.cancelled() => return false,
                () = local.cancelled() => return true,
                () = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
            }
        }
    }

    /// Take back `hex`'s machine. Only a confirmed missing machine returns
    /// `None`; lookup failures keep the placement available for retry.
    async fn adopt_placed(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
        boot: &BootReporter,
    ) -> CloudResult<Option<crate::fleet::MachineView>> {
        let templates = self
            .plan_sync()
            .map(|plans| plans.templates(&agent.owner()))
            .unwrap_or_default();
        let git = self.adopt_git_claim(agent, repos, identity).await?;
        let adopted = boot
            .wait(
                BootStage::Connect,
                format!("boxd is looking up {} ({})", agent.machine, agent.name),
                Some(boxd::CALL_TIMEOUT),
                self.fleet.adopt_if_present(
                    hex,
                    &agent.zns,
                    &agent.project,
                    &agent.machine,
                    templates,
                    git,
                ),
            )
            .await?;
        if !self.placements.lock().agents.contains_key(hex) {
            self.fleet.detach(hex);
            return Ok(None);
        }
        if let Some(view) = &adopted {
            boot.log(
                BootStage::Connect,
                false,
                format!("{} is {}", agent.machine, view.state.label()),
            );
            self.place_in_directory(hex, agent, view);
        }
        Ok(adopted)
    }

    /// A cold fleet entry need not mean a missing machine: boot's lookup
    /// may have failed. Reuse the persisted claim rather than provisioning.
    pub(super) async fn existing_machine(
        &self,
        hex: &str,
        boot: &BootReporter,
    ) -> CloudResult<Option<crate::fleet::MachineView>> {
        if let Some(view) = self.fleet.view(hex) {
            return Ok(Some(view));
        }
        let placed = self.placements.lock().agents.get(hex).cloned();
        let Some(agent) = placed else { return Ok(None) };
        let repos = self.repo_sync();
        let identity = if agent.repo.is_some() {
            repos.identity().await
        } else {
            None
        };
        self.adopt_placed(hex, &agent, &repos, identity.as_ref(), boot)
            .await
    }

    /// The machine `hex` runs on, taken back from boxd first when this
    /// hub has not yet: a wake, a turn reconnect or a repeated placement
    /// needs it.
    pub(super) async fn ensure_adopted(
        &self,
        hex: &str,
        boot: &BootReporter,
    ) -> CloudResult<crate::fleet::MachineView> {
        self.existing_machine(hex, boot)
            .await?
            .ok_or_else(|| crate::CloudError::NotFound {
                what: "machine",
                name: hex.to_string(),
            })
    }
}
