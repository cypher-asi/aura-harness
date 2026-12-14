//! A changed target branch, given to a runner already up: its clone's
//! setting is written ([`crate::workspace::set_target`]), and the
//! runner's queue follows it on its next turn
//! (`aura_exec_merge_queue::TargetFollower`), with no restart.

use super::super::CloudHub;
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::queue_runner::runner_spec;
use std::time::Duration;

/// Longest the write of the setting on the runner may take.
const SET_TIMEOUT: Duration = Duration::from_secs(60);

impl CloudHub {
    /// Make `target` the merge queue target of `repo`'s runner on
    /// `machine`.
    ///
    /// # Errors
    ///
    /// `target` is not a safe branch name, or the machine couldn't run
    /// the command or it failed.
    pub async fn set_runner_target(
        &self,
        machine: &str,
        repo: &RepoRef,
        target: &str,
    ) -> CloudResult<()> {
        if self.managed.is_some() {
            return Err(crate::managed::reconnect::refused());
        }
        let spec = runner_spec(machine, &repo.full_name());
        let dir = spec.repo.display().to_string();
        let command = format!(
            "set -e; cd '{dir}'; {}",
            crate::workspace::set_target(target)?
        );
        let out = self
            .fleet
            .provider()
            .exec(machine, &command, None, SET_TIMEOUT)
            .await?;
        if out.success() {
            tracing::info!(%machine, %target, "The merge queue runner follows the new target branch");
            return Ok(());
        }
        Err(CloudError::ExecFailed {
            machine: machine.to_string(),
            command: "set the merge queue runner's target branch".to_string(),
            exit_code: out.exit_code,
            stderr: out.stderr_summary(400),
        })
    }
}
