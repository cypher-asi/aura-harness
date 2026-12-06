//! Checkpoints of a cloud member's unshipped work, taken and restored on
//! its machine (`docs/unshipped-work.md`).
//!
//! The hub runs `aura node checkpoint|restore --member <hex>` in the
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
use super::CloudHub;
use crate::machine_env::WORKSPACE_DIR;

/// The installed aura on a machine.
pub(super) const AURA: &str = "/usr/local/bin/aura";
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
        let command = format!("{AURA} node checkpoint --member {hex} --max-mb {max_mb}");
        match self.run_in_workspace(&machine, &command, timeout).await? {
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
        let command = format!("{AURA} node restore --member {hex}");
        match self.run_in_workspace(&machine, &command, timeout).await {
            Ok(Report::Restore(restore)) => restore,
            Ok(_) => failed("the machine answered with a checkpoint".to_string()),
            Err(why) => failed(why.message.into()),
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

    /// Run `command` in `machine`'s workspace and read its report.
    pub(super) async fn run_in_workspace(
        &self,
        machine: &str,
        command: &str,
        timeout: Duration,
    ) -> Result<Report, Failed> {
        let script = format!("cd \"{WORKSPACE_DIR}\" && {command}");
        let provider = self.fleet.provider();
        let ran = provider.exec(machine, &script, None, timeout);
        let output = match tokio::time::timeout(timeout, ran).await {
            Err(_) => {
                return Err(Failed::new(
                    FailKind::Network,
                    format!("its machine didn't answer in {}s", timeout.as_secs()),
                ))
            }
            Ok(Err(error)) => {
                return Err(Failed::new(
                    FailKind::Network,
                    format!("its machine can't be reached: {error}"),
                ))
            }
            Ok(Ok(output)) => output,
        };
        Report::parse(&output.stdout_text()).ok_or_else(|| {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail: String = stderr
                .trim()
                .chars()
                .rev()
                .take(300)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            Failed::new(
                FailKind::Other,
                format!(
                    "its machine's aura can't checkpoint (exit {}; an update is due): {tail}",
                    output.exit_code
                ),
            )
        })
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
