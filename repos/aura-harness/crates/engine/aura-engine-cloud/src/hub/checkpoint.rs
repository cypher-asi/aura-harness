//! Checkpoints of a cloud member's unshipped work, taken and restored on
//! its machine (`docs/unshipped-work.md`).
//!
//! Managed members use the authenticated workspace API of their assigned node.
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
use crate::work_recovery::{WorkReply, WorkRequest};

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
        let report = if self.managed_fleet() {
            let operation = WorkRequest::Checkpoint {
                member: hex.clone(),
                max_mb,
            };
            self.managed_recovery(&hex, &machine, operation, timeout)
                .await?
        } else {
            let args = format!("node checkpoint --member {hex} --max-mb {max_mb}");
            self.run_aura(&machine, &hex, &args, timeout).await?
        };
        match report {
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
        let (claimed, token) = self
            .fleet
            .claimed_machine(hex)
            .filter(|(claimed, _)| {
                claimed.name == machine
                    && claimed
                        .labels
                        .get(crate::names::LABEL_AGENT)
                        .map(String::as_str)
                        == Some(hex)
            })
            .ok_or_else(|| {
                Failed::new(
                    FailKind::Other,
                    "no matching authenticated managed node; reconnect the member",
                )
            })?;
        let base = claimed.url();
        let node = NodeClient::new(claimed.name, base, token);
        managed_work::request(&node, operation, timeout)
            .await
            .map_err(|why| Failed::new(FailKind::Other, why.to_string()))
    }

    async fn managed_recovery(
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
