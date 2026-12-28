//! Checkpoints of a cloud member's unshipped work, taken and restored on
//! its machine (`docs/unshipped-work.md`).
//!
//! A managed member's machine can't push, so the hub reads its work off
//! the machine and saves it from the project ([`carried`]); a restore
//! there still asks the assigned node's authenticated workspace API.
//! For unmanaged members the hub runs `aura node checkpoint|restore --member <hex>` in the
//! machine's workspace over boxd's exec API, which needs no node and
//! reaches a stuck one; the command pushes to or fetches from `origin`
//! with the machine's own git credentials and prints one
//! [`REPORT_PREFIX`](aura_exec_tools::git_tool::checkpoint::REPORT_PREFIX)
//! line, read back here.
//!
//! ## Invariants
//!
//! - A machine whose build has no such command, or whose answer can't be
//!   read, has an unconfirmed checkpoint ([`FailKind::Other`]): the
//!   guards treat that as unsaved, never as saved.
//! - Only members the app named ([`CloudHub::set_checkpoint_members`])
//!   are checkpointed before their machine sleeps; a sleeping machine is
//!   never woken for it, and a failure never keeps a machine awake.

use std::collections::HashSet;
use std::time::Duration;

use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::{
    FailKind, Failed, Report, Restore, RestoreState, Saved,
};
use parking_lot::Mutex;

use super::unsaved::unreadable;
use super::{managed_work, node_client::NodeClient, CloudHub};
use crate::names::{owner_tag, LABEL_AGENT, LABEL_INSTALL, LABEL_OWNER, LABEL_ROLE, ROLE_AGENT};
use crate::provider::{MachineInfo, MachineStatus};
use crate::work_recovery::{WorkReply, WorkRequest};

mod carried;
mod on_origin;
mod position;
#[cfg(test)]
mod reconnect_tests;

/// Longest a checkpoint before a machine sleeps may take.
const BEFORE_SLEEP: Duration = Duration::from_secs(180);

/// How a checkpoint of a cloud member went.
pub type CheckpointResult = Result<Saved, Failed>;

/// The members checkpointed before their machines sleep, and what came
/// of it, for the app.
#[derive(Default)]
pub(super) struct SleepCheckpoints {
    members: Mutex<HashSet<AgentId>>,
    reports: Mutex<Vec<(AgentId, CheckpointResult)>>,
    /// The saves the hub carries for managed members, one of each at a time
    carrying: carried::Carrying,
}

impl CloudHub {
    /// Checkpoint `agent`'s work on its machine within `timeout`, the
    /// uncommitted files cut at `max_mb`. With `wake` false a sleeping
    /// machine is not woken, and the checkpoint fails as not taken.
    pub async fn checkpoint_work(
        &self,
        agent: AgentId,
        max_mb: u64,
        wake: bool,
        timeout: Duration,
    ) -> CheckpointResult {
        let hex = agent.to_hex();
        let machine = self.checkpoint_machine(agent, wake)?;
        if self.managed_fleet() {
            return self
                .carry_checkpoint(agent, &machine, max_mb, timeout)
                .await;
        }
        let args = format!("node checkpoint --member {hex} --max-mb {max_mb}");
        match self.run_aura(&machine, &hex, &args, timeout).await? {
            Report::Saved(saved) => Ok(saved),
            Report::Failed(failed) => Err(failed),
            Report::Restore(_) => Err(Failed::new(
                FailKind::Other,
                "the machine answered with a restore",
            )),
        }
    }

    /// Restore `agent`'s newest checkpoint on its machine within
    /// `timeout`.
    pub async fn restore_work(&self, agent: AgentId, timeout: Duration) -> Restore {
        let hex = agent.to_hex();
        let failed = |why: String| Restore::only(RestoreState::Failed, why);
        let machine = match self.checkpoint_machine(agent, true) {
            Ok(machine) => machine,
            Err(why) => return failed(why.message.into()),
        };
        let result = if self.managed_fleet() {
            let operation = WorkRequest::Restore {
                member: hex.clone(),
            };
            self.managed_recovery(&hex, &machine, operation, timeout)
                .await
        } else {
            let args = format!("node restore --member {hex}");
            self.run_aura(&machine, &hex, &args, timeout).await
        };
        match result {
            Ok(Report::Restore(restore)) => restore,
            Ok(_) => failed("the machine answered with a checkpoint".to_string()),
            // The hub can't restore there either, but it can say what the
            // member's checkpoint is to the machine ([`on_origin`]).
            Err(why) if self.managed_fleet() => {
                let told = self.unrestored(agent, &machine, &why.message);
                let told = tokio::time::timeout(timeout, told).await;
                told.unwrap_or_else(|_| failed(why.message.into()))
            }
            Err(why) => failed(why.message.into()),
        }
    }

    /// Use only the current placement's authenticated claim: never claim over
    /// provider exec, use another member's token, or retry on a different path.
    pub(super) async fn managed_work_request(
        &self,
        hex: &str,
        machine: &str,
        operation: WorkRequest,
        timeout: Duration,
    ) -> Result<WorkReply, Failed> {
        let node = self.managed_node(hex, machine)?;
        managed_work::request(&node, operation, timeout)
            .await
            .map_err(|why| Failed::new(FailKind::Other, why.to_string()))
    }

    /// Whether a later checkpoint can repair a missing claim on this
    /// machine without waking it. The claim itself rechecks the binding.
    #[must_use]
    pub fn can_reconnect_checkpoint(&self, agent: AgentId) -> bool {
        let hex = agent.to_hex();
        self.managed_fleet()
            && self.fleet.provider().managed_bootstrap().is_some()
            && self.fleet.view(&hex).is_some_and(|view| {
                view.machine.status == MachineStatus::Running
                    && self.matches_managed_placement(&hex, &view.machine, false)
            })
    }

    /// Before reading a checkpoint, join an in-flight startup claim or get
    /// a missing one through the managed API. Inspections remain passive.
    async fn checkpoint_node(&self, hex: &str, machine: &str) -> Result<NodeClient, Failed> {
        if self.fleet.node_token(hex).is_none() {
            self.fleet
                .claim_running_managed(hex, |target| {
                    target.name == machine && self.matches_managed_placement(hex, target, false)
                })
                .await
                .map_err(|err| {
                    Failed::new(
                        FailKind::Other,
                        format!("could not reconnect the member: {err}"),
                    )
                })?;
        }
        // A poll can observe sleep while this checkpoint waits at either
        // per-member gate. A skipped check must not produce a failure notice.
        if self
            .fleet
            .view(hex)
            .is_some_and(|view| view.state.is_asleep())
        {
            return Err(Failed::new(FailKind::Skipped, "its machine sleeps"));
        }
        self.managed_node(hex, machine)
    }

    /// A slot name is reusable. A saved generation must match. On legacy
    /// placements the API still has to verify its own original instance,
    /// generation and domain against the open launch for this agent.
    /// Inventory alone never grants access or authorizes teardown.
    pub(super) fn matches_managed_placement(
        &self,
        hex: &str,
        target: &MachineInfo,
        already_claimed: bool,
    ) -> bool {
        if self.stop.is_cancelled() || !self.placed_by_current_user(hex) {
            return false;
        }
        let file = self.placements.lock();
        let Some(placed) = file.agents.get(hex) else {
            return false;
        };
        let labels = &target.labels;
        if placed.machine != target.name || labels.get(LABEL_AGENT).map(String::as_str) != Some(hex)
        {
            return false;
        }
        let Some(generation) = labels.get("aura.generation") else {
            return already_claimed && !file.allocations.contains_key(hex);
        };
        labels.get(LABEL_ROLE).map(String::as_str) == Some(ROLE_AGENT)
            && labels.get(LABEL_OWNER) == Some(&owner_tag(&placed.owner()))
            && labels.get(LABEL_INSTALL) == Some(&file.install)
            && crate::build_cache::is_sha256(generation)
            && file
                .allocations
                .get(hex)
                .is_none_or(|saved| saved == generation)
    }

    /// A client of `hex`'s node on `machine`, by the placement's own
    /// authenticated claim.
    pub(super) fn managed_node(&self, hex: &str, machine: &str) -> Result<NodeClient, Failed> {
        let (claimed, token) = self
            .fleet
            .claimed_machine(hex)
            .filter(|(claimed, _)| {
                claimed.name == machine
                    && claimed.status == MachineStatus::Running
                    && self.matches_managed_placement(hex, claimed, true)
            })
            .ok_or_else(|| {
                Failed::new(
                    FailKind::Other,
                    "no matching authenticated managed node; reconnect the member",
                )
            })?;
        let base = claimed.url();
        Ok(NodeClient::new(claimed.name, base, token))
    }

    pub(super) async fn managed_recovery(
        &self,
        hex: &str,
        machine: &str,
        operation: WorkRequest,
        timeout: Duration,
    ) -> Result<Report, Failed> {
        match self
            .managed_work_request(hex, machine, operation, timeout)
            .await?
        {
            WorkReply::Recovery {
                report: Report::Failed(why),
            } => Err(why),
            WorkReply::Recovery { report } => Ok(report),
            WorkReply::Inspection { .. } => Err(Failed::new(
                FailKind::Other,
                "the node answered with an inspection",
            )),
        }
    }

    /// The machine of placed `agent` a checkpoint may run on.
    fn checkpoint_machine(&self, agent: AgentId, wake: bool) -> Result<String, Failed> {
        let hex = agent.to_hex();
        let Some((machine, _)) = self.loss_without_copy(agent) else {
            return Err(Failed::new(FailKind::Other, "it has no cloud machine"));
        };
        let state = self.fleet.view(&hex).map(|view| view.state);
        let asleep = state.as_ref().is_some_and(crate::fleet::VmState::is_asleep);
        if asleep && !wake {
            return Err(Failed::new(FailKind::Skipped, "its machine sleeps"));
        }
        if let Some(why) = state.as_ref().and_then(unreadable).filter(|_| !asleep) {
            return Err(Failed::new(
                FailKind::Other,
                format!("its machine wasn't read: {why}"),
            ));
        }
        Ok(machine)
    }

    /// Checkpoint `members`' machines before they sleep, from now on.
    pub fn set_checkpoint_members(&self, members: HashSet<AgentId>) {
        *self.sleep_checkpoints.members.lock() = members;
    }

    /// What the checkpoints before sleeps came to since the app last
    /// looked.
    pub fn take_sleep_checkpoints(&self) -> Vec<(AgentId, CheckpointResult)> {
        std::mem::take(&mut *self.sleep_checkpoints.reports.lock())
    }

    /// Checkpoint awake `agent` before its machine sleeps, when it is a
    /// member the app named. Best effort: the disk stays, and a failure
    /// is kept for the app to show.
    pub(super) async fn checkpoint_before_sleep(&self, agent: AgentId) {
        if !self.sleep_checkpoints.members.lock().contains(&agent) {
            return;
        }
        let result = self.checkpoint_work(agent, 100, false, BEFORE_SLEEP).await;
        if let Err(failed) = &result {
            tracing::warn!(%agent, kind = failed.kind.as_str(), "the checkpoint before its machine slept failed");
        }
        self.sleep_checkpoints.reports.lock().push((agent, result));
    }
}
