//! Claiming a machine's node for its agent, and taking back the machines
//! placed agents had.

use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::names::{self, LABEL_OWNER};
use crate::provider::{MachineInfo, MachineStatus};
use aura_config::BoxdToken;
use aura_core_protocol::cloud::{
    GitClaim, NodeClaim, NodeClaimed, NodeRole, PlanTemplate, VaultEnv, NODE_PROTOCOL,
};
use aura_core_types::time::now_ms;
use aura_core_types::{VmEvent, VmPayload};
use std::collections::BTreeMap;
use std::time::Instant;

use super::model_revision::WakeRevision;
use super::{
    random_token, Entry, MachineView, VmFleet, VmState, AUTO_SUSPEND_SECS, CLAIM_COMMAND,
    CLAIM_TIMEOUT, NODE_TOKEN_LIFE,
};

/// Which nodes a claim takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Accept {
    /// Any node. One older than this hub is still claimed, so its agent
    /// can be brought back; new work checks it first
    /// ([`VmFleet::check_node_protocol`]).
    Any,
    /// Only a node that speaks this hub's [`NODE_PROTOCOL`]: an older one
    /// fails the claim.
    Current,
}

/// [`CloudError::OutdatedNode`] unless `protocol`, what `machine`'s node
/// answered its claim with, is at least this hub's [`NODE_PROTOCOL`].
fn check_protocol(machine: &str, protocol: u32) -> CloudResult<()> {
    if protocol >= NODE_PROTOCOL {
        return Ok(());
    }
    Err(CloudError::OutdatedNode {
        machine: machine.to_string(),
        has: protocol,
        needs: NODE_PROTOCOL,
    })
}

/// What a node answered its claim with, as boot facts.
fn claim_facts(boot: &BootReporter, claimed: &NodeClaimed) {
    boot.fact(
        "node",
        format!("{} on port {}", claimed.node_id, claimed.port),
    );
    if claimed.sealed > 0 {
        boot.fact("sealed", format!("{} inherited agents", claimed.sealed));
    }
}

/// What a claim waits on, as shown: the claim's own output carries
/// tokens and is never streamed, so this is all a boot shows of it.
fn claim_waits_on(machine: &str) -> String {
    format!("`{CLAIM_COMMAND}` on {machine} (the node starts and takes its tokens)")
}

/// What a claim needs from an agent's machine entry.
pub(super) struct ClaimTarget {
    pub(super) machine: MachineInfo,
    pub(super) ledger: String,
    pub(super) owner: String,
    pub(super) plans: Vec<PlanTemplate>,
    pub(super) vault_env: Vec<VaultEnv>,
    pub(super) git: Option<GitClaim>,
}

impl VmFleet {
    /// Give `agent`'s node fresh tokens, sealing `seal`: over `Exec`, or
    /// through the Aura API for a managed slot, which gives the hub no
    /// shell ([`Self::claim_managed`]).
    ///
    /// # Errors
    ///
    /// When the command fails or answers something unreadable, or the API
    /// refuses the claim.
    pub async fn claim(&self, agent: &str, seal: &[String]) -> CloudResult<NodeClaimed> {
        self.claim_with_revision(agent, seal)
            .await
            .map(|(node, _)| node)
    }

    async fn claim_with_revision(
        &self,
        agent: &str,
        seal: &[String],
    ) -> CloudResult<(NodeClaimed, Option<WakeRevision>)> {
        let target = self.claim_target(agent)?;
        if let Some(api) = self.provider.managed_bootstrap() {
            return self.claim_managed(api, agent, &target, seal).await;
        }
        self.attach_plan_secrets(agent, &target).await;
        self.ensure_domain(agent, &target.machine.name).await;
        let node_token = random_token();
        let claim = self.node_claim(&target, &node_token, seal);
        let claimed = self.send_claim(&target.machine, &claim).await?;
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            Self::mark_claimed(entry, node_token, &claimed);
        }
        self.note_plans_sent(agent, &claim.plans);
        self.ensure_run_alone(agent, &target.machine.name).await;
        self.row(
            &target.ledger,
            &VmPayload {
                reason: (!seal.is_empty()).then(|| format!("sealed {} agents", claimed.sealed)),
                ..Self::base_row(VmEvent::Claimed, &target.machine)
            },
        );
        Ok((claimed, None))
    }

    /// [`Self::claim`] of `agent`'s machine `machine` as the
    /// [`BootStage::Claim`] stage of `boot`, showing what the node
    /// answered. A node `accept` doesn't take fails the stage.
    pub(super) async fn claim_reported(
        &self,
        agent: &str,
        machine: &str,
        seal: &[String],
        accept: Accept,
        boot: &BootReporter,
    ) -> CloudResult<Option<WakeRevision>> {
        self.claim_reported_as(BootStage::Claim, (agent, machine), seal, accept, boot)
            .await
    }

    /// [`Self::claim_reported`] shown as `stage`: [`BootStage::Reclaim`]
    /// once an update restarted the node.
    pub(super) async fn claim_reported_as(
        &self,
        stage: BootStage,
        (agent, machine): (&str, &str),
        seal: &[String],
        accept: Accept,
        boot: &BootReporter,
    ) -> CloudResult<Option<WakeRevision>> {
        let (claimed, revision) = boot
            .run(stage, async {
                let (claimed, revision) = boot
                    .wait(
                        stage,
                        claim_waits_on(machine),
                        Some(CLAIM_TIMEOUT),
                        self.claim_with_revision(agent, seal),
                    )
                    .await?;
                if accept == Accept::Current {
                    check_protocol(machine, claimed.protocol)?;
                }
                Ok::<_, CloudError>((claimed, revision))
            })
            .await?;
        claim_facts(boot, &claimed);
        Ok(revision)
    }

    /// [`CloudError::OutdatedNode`] when `agent`'s node, as last claimed,
    /// speaks an older protocol than this hub, so a turn there would
    /// start without the agent's conversation.
    ///
    /// # Errors
    ///
    /// That, or [`CloudError::NotFound`] when the agent has no machine.
    pub fn check_node_protocol(&self, agent: &str) -> CloudResult<()> {
        let (machine, protocol) = {
            let machines = self.machines.lock();
            let entry = machines.get(agent).ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: agent.to_string(),
            })?;
            (entry.machine.name.clone(), entry.node_protocol)
        };
        check_protocol(&machine, protocol)
    }

    /// The claim giving `target`'s node `node_token`, sealing `seal`.
    pub(super) fn node_claim(
        &self,
        target: &ClaimTarget,
        node_token: &BoxdToken,
        seal: &[String],
    ) -> NodeClaim {
        NodeClaim {
            node_id: target.machine.name.clone(),
            node_token: node_token.expose().to_string(),
            // A token for this claim alone, which no other node holds:
            // nodes take mail only from the hub (`docs/cloud-isolation.md`
            // I5), and an older node, which would still take a peer's
            // mail with it, gets one no peer has.
            mesh_token: random_token().expose().to_string(),
            seal: seal.to_vec(),
            owner: (!target.owner.is_empty()).then(|| target.owner.clone()),
            plans: target.plans.clone(),
            git: target.git.clone(),
            public_url: Some(target.machine.url()),
            vault_env: target.vault_env.clone(),
            role: Some(NodeRole::Agent),
            expires_in_secs: Some(NODE_TOKEN_LIFE.as_secs()),
        }
    }

    pub(super) fn claim_target(&self, agent: &str) -> CloudResult<ClaimTarget> {
        let machines = self.machines.lock();
        let entry = machines.get(agent).ok_or_else(|| CloudError::NotFound {
            what: "machine",
            name: agent.to_string(),
        })?;
        Ok(ClaimTarget {
            machine: entry.machine.clone(),
            ledger: entry.ledger.clone(),
            owner: entry.owner.clone(),
            plans: entry.plans.clone(),
            vault_env: entry.vault_env.clone(),
            git: entry.git.clone(),
        })
    }

    /// Run [`CLAIM_COMMAND`] on `machine` with `claim` on its stdin: what
    /// the node answered, or what a node that answers nothing readable
    /// is taken to have said (no [`NODE_PROTOCOL`] at all).
    pub(super) async fn send_claim(
        &self,
        machine: &MachineInfo,
        claim: &NodeClaim,
    ) -> CloudResult<NodeClaimed> {
        let stdin = serde_json::to_vec(claim).map_err(|err| CloudError::InvalidResponse {
            op: "claim",
            message: err.to_string(),
        })?;
        let output = self
            .provider
            .exec(&machine.name, CLAIM_COMMAND, Some(stdin), CLAIM_TIMEOUT)
            .await?;
        if !output.success() {
            return Err(CloudError::ExecFailed {
                machine: machine.name.clone(),
                command: CLAIM_COMMAND.to_string(),
                exit_code: output.exit_code,
                stderr: output.stderr_tail(400),
            });
        }
        if let Some(claimed) = read_claimed(&output.stdout) {
            return Ok(claimed);
        }
        // A node from before the protocol answers nothing readable. So
        // might a current one whose answer came with other output: say
        // what it was, since this answer turns its commit tools off.
        let said = String::from_utf8_lossy(&output.stdout);
        tracing::warn!(
            machine = %machine.name,
            answer = %said.chars().take(300).collect::<String>(),
            "the node's claim answer wasn't readable; taking it for a node from before the protocol"
        );
        Ok(NodeClaimed {
            node_id: machine.name.clone(),
            port: crate::machine_env::NODE_PORT,
            sealed: claim.seal.len(),
            protocol: 0,
            tools: Vec::new(),
            build: None,
            features: Vec::new(),
        })
    }

    /// Give `machine` the idle settings it keeps working by while no hub
    /// talks to it: no auto-suspend ([`AUTO_SUSPEND_SECS`]), and the
    /// connections it opens itself (model calls, git) keep it awake.
    ///
    /// # Errors
    ///
    /// When boxd refuses either setting.
    pub(super) async fn run_alone(&self, machine: &str) -> CloudResult<()> {
        self.provider
            .set_auto_suspend(machine, AUTO_SUSPEND_SECS)
            .await?;
        self.provider.set_idle_ignore_outbound(machine, false).await
    }

    /// `agent`'s machine has the settings of [`Self::run_alone`].
    pub(super) fn note_run_alone(&self, agent: &str) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.idle_set = true;
        }
    }

    /// [`Self::run_alone`] for `agent`'s machine, unless it has the
    /// settings already (a machine made before them, taken back after a
    /// restart). A failure is only logged: its next claim tries again.
    async fn ensure_run_alone(&self, agent: &str, machine: &str) {
        let set = self
            .machines
            .lock()
            .get(agent)
            .is_none_or(|entry| entry.idle_set);
        if set {
            return;
        }
        match self.run_alone(machine).await {
            Ok(()) => self.note_run_alone(agent),
            Err(err) => {
                tracing::warn!(machine, error = %err, "could not set the machine to keep working while the hub is away");
            }
        }
    }

    /// This entry's node holds `node_token` now and answered `claimed`: its
    /// machine is up and ready for work.
    pub(super) fn mark_claimed(entry: &mut Entry, node_token: BoxdToken, claimed: &NodeClaimed) {
        entry.awaiting_wake_claim = false;
        entry.node_token = Some(node_token);
        entry.claimed_at = Some(Instant::now());
        entry.node_protocol = claimed.protocol;
        entry.node_tools.clone_from(&claimed.tools);
        entry.node_features.clone_from(&claimed.features);
        entry.node_build.clone_from(&claimed.build);
        entry.state = if entry.busy == 0 {
            VmState::Ready
        } else {
            VmState::Busy
        };
        entry.machine.status = MachineStatus::Running;
        entry.idle_since = Instant::now();
    }

    /// Take over a machine that already exists for `agent` (after a hub
    /// restart). It is claimed again with fresh tokens when it next
    /// runs ([`Self::ensure_awake`]).
    ///
    /// `claim` is the placement's owner tag and the plans named for it.
    /// A machine labelled for someone else keeps that tag on its claim,
    /// and is relabelled: the node refuses a plan secret that is not its
    /// claim's owner's. An empty tag keeps the label.
    ///
    /// # Errors
    ///
    /// [`CloudError::NotFound`] when the machine is gone.
    pub async fn adopt(
        &self,
        agent: &str,
        agent_zns: &str,
        project: &str,
        machine: &str,
        claim: (&str, Vec<PlanTemplate>),
        git: Option<GitClaim>,
    ) -> CloudResult<MachineView> {
        self.adopt_if_present(agent, agent_zns, project, machine, claim, git)
            .await?
            .ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            })
    }

    /// [`Self::adopt`], with `Ok(None)` when boxd answered that the
    /// machine is gone. A lookup that failed (a timeout, an outage) is
    /// an error: it says nothing about the machine.
    pub(crate) async fn adopt_if_present(
        &self,
        agent: &str,
        agent_zns: &str,
        project: &str,
        machine: &str,
        (owner, plans): (&str, Vec<PlanTemplate>),
        git: Option<GitClaim>,
    ) -> CloudResult<Option<MachineView>> {
        let gate = self.claim_gate(agent);
        let _guard = gate.lock().await;
        if let Some(view) = self.view(agent) {
            return Ok(Some(view));
        }
        let Some(mut info) = self.provider.get(machine).await? else {
            return Ok(None);
        };
        let state = match info.status {
            MachineStatus::Standby => VmState::Standby,
            MachineStatus::Hibernated | MachineStatus::Stopped => VmState::Hibernated,
            MachineStatus::Error => VmState::Error("boxd reports an error".into()),
            _ => VmState::Claiming,
        };
        let owner = self.owner_on_adopt(&mut info, owner).await;
        self.machines.lock().insert(
            agent.to_string(),
            Entry {
                owner,
                plans,
                vault_env: Vec::new(),
                plans_sent: false,
                attached: Vec::new(),
                git,
                project: project.to_string(),
                ledger: names::machine_ledger(agent_zns),
                machine: info,
                state,
                busy: 0,
                idle_since: Instant::now(),
                awaiting_wake_claim: false,
                node_token: None,
                claimed_at: None,
                node_protocol: 0,
                node_tools: Vec::new(),
                node_features: Vec::new(),
                node_build: None,
                installed_build: None,
                usage: None,
                seen_ms: now_ms(),
                idle_set: false,
                domain_pinned: false,
            },
        );
        self.view(agent).map(Some).ok_or(CloudError::NotFound {
            what: "machine",
            name: machine.to_string(),
        })
    }

    /// The owner tag a claim uses. `placement` wins over a stale label,
    /// and the machine is relabelled to match; a label boxd will not
    /// change still loses, because the claim and its plan secrets have
    /// to name one owner. An empty `placement` keeps the label.
    async fn owner_on_adopt(&self, info: &mut MachineInfo, placement: &str) -> String {
        let labeled = info.labels.get(LABEL_OWNER).cloned().unwrap_or_default();
        if placement.is_empty() {
            return labeled;
        }
        if placement != labeled {
            let set = BTreeMap::from([(LABEL_OWNER.to_string(), placement.to_string())]);
            match self.provider.set_labels(&info.name, &set).await {
                Ok(()) => {
                    info.labels
                        .insert(LABEL_OWNER.to_string(), placement.to_string());
                }
                Err(err) => {
                    tracing::warn!(
                        machine = %info.name,
                        from = %labeled,
                        to = %placement,
                        error = %err,
                        "could not record the machine's owner; its claim still uses the placement's"
                    );
                }
            }
        }
        placement.to_string()
    }
}

/// The node's claim answer in `stdout`: the whole of it, else the last
/// line that reads as one (a node may print other lines around it).
fn read_claimed(stdout: &[u8]) -> Option<NodeClaimed> {
    if let Ok(claimed) = serde_json::from_slice(stdout) {
        return Some(claimed);
    }
    String::from_utf8_lossy(stdout)
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| line.starts_with('{'))
        .find_map(|line| serde_json::from_str(line).ok())
}

#[cfg(test)]
mod read_tests {
    use super::read_claimed;

    const ANSWER: &str = r#"{"node_id":"n","port":8080,"sealed":0,"protocol":3,"tools":["git_ship"],"build":"6d654afdee60cde6"}"#;

    #[test]
    fn a_claim_answer_with_other_lines_around_it_is_still_read() {
        let plain = read_claimed(ANSWER.as_bytes()).map(|c| c.build);
        assert_eq!(plain, Some(Some("6d654afdee60cde6".to_string())));
        let noisy = format!("warning: something\n{ANSWER}\n");
        let read = read_claimed(noisy.as_bytes()).unwrap_or_else(|| panic!("read"));
        assert_eq!(read.tools, ["git_ship"]);
        assert_eq!(read.build.as_deref(), Some("6d654afdee60cde6"));
        assert!(read_claimed(b"nothing").is_none());
    }
}
