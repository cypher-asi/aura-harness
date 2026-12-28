//! Restore persisted placements without treating a provider outage as deletion.
//!
//! Only two answers let a placement go at start: the machine is gone, or
//! the provider refuses it for good (`PermissionDenied`, `Unimplemented`:
//! aura-api's managed fleet serves no machine outside the user's roster).
//! Neither destroys anything; the agent runs here again and the app hears
//! why ([`CloudHub::take_brought_home`]). Anything else is retried. A
//! placement start skipped (its agent not kept) meets the same refusal
//! on its first turn, wake or reconnect, and is let go then.

use aura_core_types::AgentId;
use std::sync::Arc;

use super::{CloudHub, PlacedAgent};
use crate::fleet::MachineView;
use crate::github::BotIdentity;
use crate::provider::MachineStatus;
use crate::repos::RepoSync;
use crate::{boxd, BootReporter, BootStage, CloudError, CloudResult};

/// A placed agent the hub let go of, with the agents spawned on its
/// machine: it runs on this computer again, for `why`.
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

fn changed() -> CloudError {
    CloudError::InvalidResponse {
        op: "reconnect",
        message: "the saved cloud machine is no longer available to this agent".into(),
    }
}

impl CloudHub {
    /// A verified archive can be waiting for confirmation of teardown.
    /// Its VM cannot accept new work even if the placement still exists.
    #[must_use]
    pub fn archive_sealed(&self, agent: AgentId) -> bool {
        self.placements
            .lock()
            .archives
            .get(&agent.to_hex())
            .is_some_and(|attempt| attempt.verified)
    }

    /// The adopted machine ID and allocation generation. Managed machine IDs
    /// are reusable slot names, so a successful hub activation must still
    /// belong to the same allocation as when it started.
    #[must_use]
    pub fn placement_identity(&self, agent: AgentId) -> Option<(String, Option<String>)> {
        let view = self.fleet.view(&agent.to_hex())?;
        self.identity_of(agent, &view)
    }

    fn identity_of(&self, agent: AgentId, view: &MachineView) -> Option<(String, Option<String>)> {
        use crate::fleet::VmState;
        let hex = agent.to_hex();
        let placed = self.placed_agent(agent)?;
        if matches!(view.state, VmState::Destroying | VmState::Error(_))
            || self.archive_sealed(agent)
            || view.machine.name != placed.machine
            || view.project != placed.project
            || !self.current_owner().manages(&placed.owner())
            || (self.managed_fleet() && !self.matches_managed_placement(&hex, &view.machine, false))
        {
            return None;
        }
        let generation = view.machine.labels.get("aura.generation").cloned();
        Some((view.machine.id.clone(), generation))
    }

    /// The active, authenticated allocation, including while the coordinator
    /// works. A saved placement alone cannot confirm a successful move.
    #[must_use]
    pub fn ready_placement_identity(&self, agent: AgentId) -> Option<(String, Option<String>)> {
        let hex = agent.to_hex();
        let view = self.fleet.view(&hex)?;
        let (claimed, _) = self.fleet.claimed_machine(&hex)?;
        if !view.state.is_awake()
            || claimed.status != MachineStatus::Running
            || view.machine != claimed
            || self.stop.is_cancelled()
        {
            return None;
        }
        self.identity_of(agent, &view)
    }

    /// An explicit request to run on the saved machine. Unlike passive
    /// verification, this wakes the same allocation and joins its claim.
    ///
    /// # Errors
    /// Fails if the placement changed, the wake failed or the node is unclaimed.
    pub async fn resume_saved_placement(
        self: &Arc<Self>,
        agent: AgentId,
        boot: &BootReporter,
    ) -> CloudResult<MachineView> {
        let _transfer = self.begin_transfer(agent)?;
        self.resume_placement_locked(agent, boot).await
    }

    /// The caller holds the placement transfer lock through the wake.
    pub(super) async fn resume_placement_locked(
        self: &Arc<Self>,
        agent: AgentId,
        boot: &BootReporter,
    ) -> CloudResult<MachineView> {
        let hex = agent.to_hex();
        let saved = self.saved_machine(agent, boot).await?;
        let unavailable = || CloudError::InvalidResponse {
            op: "reconnect",
            message: "the saved machine changed or its node is not ready".into(),
        };
        let identity = self.identity_of(agent, &saved).ok_or_else(unavailable)?;
        let view = self
            .fleet
            .ensure_awake_pinned(&hex, &saved.machine, boot)
            .await?;
        if self.ready_placement_identity(agent) != Some(identity) {
            return Err(unavailable());
        }
        self.ensure_link(&hex);
        Ok(view)
    }

    /// Reconnect a saved placement that startup skipped while the agent
    /// was archived. Never provision a second VM or wake an idle one.
    ///
    /// # Errors
    /// Fails if the saved placement is missing, sealed or cannot be verified.
    pub async fn verify_saved_placement(
        &self,
        agent: AgentId,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let _transfer = self.begin_transfer(agent)?;
        let hex = agent.to_hex();
        let view = self.saved_machine(agent, boot).await?;
        // Adoption installs no credentials. Join a running node's startup
        // claim without waking an idle machine for a passive check.
        if !view.state.is_asleep() && self.fleet.provider().managed_bootstrap().is_some() {
            self.fleet
                .claim_running_managed(&hex, |target| {
                    crate::fleet::VmFleet::same_claim_target(&view.machine, target)
                        && self.matches_managed_placement(&hex, target, false)
                })
                .await?;
            self.managed_node(&hex, &view.machine.name)
                .map_err(|_| changed())?;
        }
        Ok(())
    }

    async fn saved_machine(&self, agent: AgentId, boot: &BootReporter) -> CloudResult<MachineView> {
        let hex = agent.to_hex();
        if self.archive_sealed(agent) || !self.placed_by_current_user(&hex) {
            return Err(changed());
        }
        let cold = !self.fleet.has(&hex);
        match self.existing_machine(&hex, boot).await {
            Ok(Some(view)) if self.identity_of(agent, &view).is_some() => Ok(view),
            Ok(Some(view)) => {
                // Do not leave a newly discovered namesake in the routing
                // table or cache. Preserve the original saved placement.
                if cold {
                    self.fleet.detach(&hex);
                    self.clear_runtime_placement(&hex, &view.project);
                }
                Err(changed())
            }
            Ok(None) => {
                // Only a confirmed absence (including the original region)
                // lets the app release the placement. Outages keep it.
                let err = changed();
                self.let_go_refused(&hex, &err);
                Err(err)
            }
            Err(err) => {
                if refused_for_good(&err) {
                    self.let_go_refused(&hex, &err);
                }
                Err(err)
            }
        }
    }

    /// The agents let go of since the last call, at start or when a
    /// turn, wake or reconnect found their machine refused.
    pub fn take_brought_home(&self) -> Vec<BroughtHome> {
        std::mem::take(&mut *self.brought_home.lock())
    }

    fn let_go(&self, hex: &str, agent: &PlacedAgent, why: String) {
        if self.placements.lock().archives.contains_key(hex) {
            return;
        }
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
                    format!(
                        "{} is refused ({err}); {} runs here again",
                        agent.machine, agent.name
                    ),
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

    /// Let go of the placements in `unkept` (agents the app no longer keeps:
    /// archived or removed) whose machine is gone or refused for good.
    /// Start never takes them back, and without a list of this install's
    /// machines (aura-api's managed fleet gives none) the sweep never ends
    /// them, so they would stay placed for good. A machine still there,
    /// or one a lookup fails on now, keeps its placement for the sweep.
    pub(super) async fn release_unkept(&self, unkept: Vec<(String, PlacedAgent)>) {
        let provider = self.fleet.provider();
        let mut released = 0;
        for (hex, agent) in unkept {
            if self.stop.is_cancelled() {
                return;
            }
            if let Some(region) = &agent.region {
                provider.locate(&agent.machine, region);
            }
            let mut found = provider.get(&agent.machine).await;
            if matches!(found, Ok(None)) && self.may_live_at_home(&agent) {
                provider.locate(&agent.machine, "");
                found = provider.get(&agent.machine).await;
            }
            match found {
                Ok(None) => {}
                Err(err) if refused_for_good(&err) => {}
                Ok(Some(_)) | Err(_) => continue,
            }
            // Its saved patch stays: it may hold work no copy has.
            {
                let mut placements = self.placements.lock();
                if placements
                    .agents
                    .get(&hex)
                    .is_none_or(|placed| placed.machine != agent.machine)
                {
                    continue;
                }
                let mut next = placements.clone();
                next.agents.remove(&hex);
                if let Err(err) = self.write_placements(&next) {
                    tracing::warn!(agent = %hex, error = %err, "could not let go of a placement");
                    continue;
                }
                *placements = next;
            }
            self.clear_runtime_placement(&hex, &agent.project);
            released += 1;
        }
        if released > 0 {
            tracing::info!(
                released,
                "let go of archived agents' placements on machines gone or refused"
            );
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
    /// needs it. A machine the provider refuses for good lets the agent
    /// go, as at start ([`Self::take_brought_home`]); the error still
    /// ends what asked.
    pub(super) async fn ensure_adopted(
        &self,
        hex: &str,
        boot: &BootReporter,
    ) -> CloudResult<crate::fleet::MachineView> {
        match self.existing_machine(hex, boot).await {
            Ok(Some(view)) => Ok(view),
            Ok(None) => Err(crate::CloudError::NotFound {
                what: "machine",
                name: hex.to_string(),
            }),
            Err(err) if refused_for_good(&err) => {
                self.let_go_refused(hex, &err);
                Err(err)
            }
            Err(err) => Err(err),
        }
    }

    /// [`Self::let_go`] of `hex` after start, its machine refused with
    /// `err`: what this hub holds for it goes, and the placement file is
    /// saved without it.
    fn let_go_refused(&self, hex: &str, err: &CloudError) {
        if self.placements.lock().archives.contains_key(hex) {
            return;
        }
        let placed = self.placements.lock().agents.get(hex).cloned();
        let Some(agent) = placed else { return };
        tracing::warn!(agent = %hex, machine = %agent.machine, error = %err, "the provider refuses this machine; the agent runs here again");
        self.let_go(
            hex,
            &agent,
            format!("its machine {} can't be reached: {err}", agent.machine),
        );
        self.save_placements();
        self.clear_runtime_placement(hex, &agent.project);
        self.fleet.detach(hex);
    }
}
