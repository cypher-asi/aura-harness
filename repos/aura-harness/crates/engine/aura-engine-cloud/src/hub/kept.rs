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
//! - Its push goes only to the recipient's repository
//!   (`docs/repository-rename.md`): the one the recipient was placed with
//!   in the cloud, else its project's origin here. With a GitHub
//!   repository ID saved for it, the kept machine's origin must be a name
//!   verified for that ID; it is moved to the current name first, since a
//!   rename's refresh never reaches kept machines. Without a saved ID, the
//!   origin must be the repository's own name, as for a placed member.
//! - A kept machine never borrows the recipient's token.

use std::path::Path;
use std::time::{Duration, Instant};

use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Report, Saved};

use super::checkpoint::CheckpointResult;
use super::checkpoint_aura::AuraRun;
use super::CloudHub;
use crate::fleet::KeptMachine;
use crate::github::RepoRef;
use crate::machine_env::WORKSPACE_DIR;
use crate::{delta, CloudError, CloudResult};

/// One save of a kept machine's work for a member.
#[derive(Debug, Clone, Copy)]
pub struct KeptCheckpoint<'a> {
    /// The kept machine
    pub machine: &'a str,
    /// The member whose newest checkpoint it becomes
    pub into: AgentId,
    /// That member's project folder here: its origin names the
    /// repository the checkpoint may go to when the member isn't placed
    /// in the cloud
    pub project_dir: &'a Path,
    /// Where the uncommitted files are cut, MB
    pub max_mb: u64,
    /// The whole save's limit
    pub timeout: Duration,
}

impl CloudHub {
    /// The machines kept for recovery of `agent`, newest window first.
    ///
    /// # Errors
    ///
    /// When boxd can't list them.
    pub async fn kept_machines(&self, agent: AgentId) -> CloudResult<Vec<KeptMachine>> {
        let mut offline = self.offline_machines(agent);
        match self.fleet.kept_machines(&agent.to_hex()).await {
            Ok(kept) => offline.extend(kept),
            Err(err) if offline.is_empty() => return Err(err),
            Err(err) => {
                tracing::warn!(%err, "Only locally recorded recovery machines are available");
            }
        }
        Ok(offline)
    }

    /// Save the work on the kept machine as the newest checkpoint of its
    /// recipient: woken for it, hibernated again after.
    pub async fn checkpoint_kept(&self, kept: &KeptCheckpoint<'_>) -> CheckpointResult {
        if self.managed_fleet() {
            return Err(Failed::new(
                FailKind::Other,
                "a kept machine has no active managed node claim; its work was not checkpointed",
            ));
        }
        let machine = kept.machine;
        self.wake_kept(machine).await?;
        let result = self.checkpoint_woken(kept).await;
        if let Err(err) = self.fleet.provider().hibernate(machine).await {
            tracing::warn!(%machine, error = %err, "a kept machine couldn't be hibernated again");
        }
        result
    }

    /// Wake kept `machine` unless it is awake already.
    async fn wake_kept(&self, machine: &str) -> Result<(), Failed> {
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
        Ok(())
    }

    /// [`Self::checkpoint_kept`] once its machine is awake: its origin
    /// checked against the recipient's repository before anything pushes.
    async fn checkpoint_woken(&self, kept: &KeptCheckpoint<'_>) -> Result<Saved, Failed> {
        let started = Instant::now();
        let hex = kept.into.to_hex();
        let original = self.recipient_repository(&hex, kept.project_dir).await;
        if let Some(original) = &original {
            self.give_kept_verified_name(kept.machine, original).await?;
        }
        let args = format!("node checkpoint --member {hex} --max-mb {}", kept.max_mb);
        let run = AuraRun {
            machine: kept.machine,
            key: kept.machine,
            args: &args,
            timeout: kept.timeout.saturating_sub(started.elapsed()),
        };
        match self.run_aura_on(&run, original.as_ref(), false).await {
            Ok(Report::Saved(saved)) => Ok(saved),
            Ok(Report::Failed(failed)) | Err(failed) => Err(failed),
            Ok(Report::Restore(_)) => Err(Failed::new(
                FailKind::Other,
                "the machine answered with a restore",
            )),
        }
    }

    /// The repository member `hex`'s checkpoint may go to: the one it was
    /// placed with in the cloud, else its project's GitHub origin here,
    /// read as a placement reads it. `None` when the project has no
    /// GitHub origin, as for a placement without one.
    async fn recipient_repository(&self, hex: &str, project_dir: &Path) -> Option<RepoRef> {
        let placed = (self.placements.lock().agents.get(hex)).and_then(|p| p.repo.clone());
        if placed.is_some() {
            return placed;
        }
        let dir = project_dir.to_owned();
        let url = tokio::task::spawn_blocking(move || delta::origin_url(&dir))
            .await
            .ok()
            .flatten();
        url.as_deref().and_then(RepoRef::from_remote)
    }

    /// Point kept `machine`'s origin at the name verified now for
    /// `original`'s saved GitHub repository ID, when one is saved. Only an
    /// origin at a name verified for that ID is moved; anything else is
    /// refused, and nothing is pushed.
    async fn give_kept_verified_name(
        &self,
        machine: &str,
        original: &RepoRef,
    ) -> Result<(), Failed> {
        let binding = self.repo_sync().binding(original).await.map_err(|_| {
            Failed::new(
                FailKind::Other,
                "can't read the verified repository binding",
            )
        })?;
        let Some(binding) = binding else {
            return Ok(());
        };
        let delivered = self
            .deliver_name(machine, WORKSPACE_DIR, original, &binding)
            .await;
        match delivered {
            Ok(()) => Ok(()),
            Err(CloudError::ExecFailed { .. }) => Err(Failed::new(
                FailKind::Other,
                format!(
                    "kept machine {machine}'s origin isn't {} (GitHub repository ID {}) \
                     or a name verified for it before; nothing was pushed",
                    binding.canonical, binding.id
                ),
            )),
            Err(err) => Err(Failed::new(
                FailKind::Network,
                format!("kept machine {machine}'s origin couldn't be checked: {err}"),
            )),
        }
    }
}
