//! Restore persisted placements without treating a provider outage as deletion.
//!
//! Only two answers let a placement go at start: the machine is gone, or
//! the provider refuses it for good (`PermissionDenied`, `Unimplemented`:
//! aura-api's managed fleet serves no machine outside the user's roster).
//! Neither destroys anything; the agent runs here again and the app hears
//! why ([`CloudHub::take_brought_home`]). Anything else is retried.

use aura_core_types::AgentId;

use super::{CloudHub, PlacedAgent};
use crate::github::BotIdentity;
use crate::repos::RepoSync;
use crate::{boxd, BootReporter, BootStage, CloudError, CloudResult};

/// A placed agent the hub let go of at start, with the agents spawned on
/// its machine: it runs on this computer again, for `why`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroughtHome {
    pub agent: AgentId,
    pub children: Vec<AgentId>,
    pub why: String,
}

/// Whether the provider will never serve this machine to this hub, so
/// retrying can't take it back.
pub(super) fn refused_for_good(err: &CloudError) -> bool {
    err.is_permission_denied()
        || matches!(err, CloudError::Rpc { code, .. } if code == "Unimplemented")
}

impl CloudHub {
    /// The agents let go of at start since the last call.
    pub fn take_brought_home(&self) -> Vec<BroughtHome> {
        std::mem::take(&mut *self.brought_home.lock())
    }

    fn let_go(&self, hex: &str, agent: &PlacedAgent, why: String) {
        self.placements.lock().agents.remove(hex);
        self.forget_quiet(hex);
        let Ok(root) = AgentId::from_hex(hex) else {
            return;
        };
        let children = agent
            .children
            .iter()
            .filter_map(|child| AgentId::from_hex(child).ok())
            .collect();
        self.brought_home.lock().push(BroughtHome {
            agent: root,
            children,
            why,
        });
    }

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
                self.let_go(hex, agent, format!("its machine {} is gone", agent.machine));
            }
            Err(err) if refused_for_good(&err) => {
                tracing::warn!(agent = %hex, machine = %agent.machine, error = %err, "the provider refuses this machine; the agent runs here again");
                boot.log(
                    BootStage::Connect,
                    true,
                    format!("{} is refused ({err}); {} runs here again", agent.machine, agent.name),
                );
                self.let_go(
                    hex,
                    agent,
                    format!("its machine {} can't be reached: {err}", agent.machine),
                );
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
                self.adopt_where_placed(hex, agent, templates, git),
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
            self.record_region(hex, view);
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
