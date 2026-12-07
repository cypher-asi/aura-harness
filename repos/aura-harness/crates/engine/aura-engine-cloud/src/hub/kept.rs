//! Members' machines kept for their recovery window
//! ([`crate::fleet::MachineEnd::Keep`], `docs/unshipped-work.md` R5.1):
//! listed for `recover_work`, and their work saved as a checkpoint of
//! any member.
//!
//! ## Invariants
//!
//! - A kept machine is woken only to save its work and hibernated again
//!   after, whatever came of it.
//! - What it saves is a checkpoint like any other: under
//!   `refs/aura/wip/<into>/<branch>`, never a branch.

use std::time::Duration;

use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Report};

use super::checkpoint::CheckpointResult;
use super::checkpoint_aura::AuraRun;
use super::CloudHub;
use crate::fleet::KeptMachine;
use crate::CloudResult;

impl CloudHub {
    /// The machines kept for recovery of `agent`, newest window first.
    ///
    /// # Errors
    ///
    /// When boxd can't list them.
    pub async fn kept_machines(&self, agent: AgentId) -> CloudResult<Vec<KeptMachine>> {
        self.fleet.kept_machines(&agent.to_hex()).await
    }

    /// Save the work on kept `machine` as the newest checkpoint of `into`
    /// within `timeout`, the uncommitted files cut at `max_mb`: woken for
    /// it, hibernated again after.
    pub async fn checkpoint_kept(
        &self,
        machine: &str,
        into: AgentId,
        max_mb: u64,
        timeout: Duration,
    ) -> CheckpointResult {
        let provider = self.fleet.provider();
        let asleep = match provider.get(machine).await {
            Ok(Some(info)) => info.status.is_asleep(),
            Ok(None) => {
                let why = format!("kept machine {machine} is gone: its window is over");
                return Err(Failed::new(FailKind::Other, why));
            }
            Err(err) => {
                let why = format!("kept machine {machine} couldn't be read: {err}");
                return Err(Failed::new(FailKind::Network, why));
            }
        };
        if asleep {
            if let Err(err) = provider.wake(machine).await {
                let why = format!("kept machine {machine} couldn't be woken: {err}");
                return Err(Failed::new(FailKind::Network, why));
            }
        }
        let hex = into.to_hex();
        let args = format!("node checkpoint --member {hex} --max-mb {max_mb}");
        // The recipient's repository is where its checkpoint may go: the
        // kept machine's origin is checked against it before the push, but
        // it never borrows the recipient's token.
        let original = self
            .placements
            .lock()
            .agents
            .get(&hex)
            .and_then(|placed| placed.repo.clone());
        let run = AuraRun {
            machine,
            key: machine,
            args: &args,
            timeout,
        };
        let result = match self.run_aura_on(&run, original.as_ref(), false).await {
            Ok(Report::Saved(saved)) => Ok(saved),
            Ok(Report::Failed(failed)) | Err(failed) => Err(failed),
            Ok(Report::Restore(_)) => Err(Failed::new(
                FailKind::Other,
                "the machine answered with a restore",
            )),
        };
        if let Err(err) = provider.hibernate(machine).await {
            tracing::warn!(%machine, error = %err, "a kept machine couldn't be hibernated again");
        }
        result
    }
}
