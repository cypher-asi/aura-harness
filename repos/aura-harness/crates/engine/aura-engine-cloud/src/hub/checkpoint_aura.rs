//! The aura a machine's checkpoints and restores run with
//! ([`CloudHub::run_aura`]): its installed one, else, when that is older
//! than `aura node checkpoint`, the hub's own build put beside it.
//!
//! A machine runs the aura its snapshot had until its node is updated,
//! and an update waits for a moment no turn runs there
//! (`node_update`). A member that works without a break would have no
//! checkpoint until then. The hub's build beside the installed one needs
//! no restart, so it runs while a turn does.
//!
//! ## Invariants
//!
//! - The installed aura and the running node are never touched here.
//! - The build beside it is staged under the same lock as a node update
//!   of that agent: the two never share the staging file at once.
//! - A machine that can't take the hub's build has an unconfirmed
//!   checkpoint ([`FailKind::Other`]), never a saved one.

use std::sync::Arc;
use std::time::Duration;

use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Report};

use super::CloudHub;
use crate::fleet::build_digest;
use crate::machine_env::WORKSPACE_DIR;
use crate::provider::ExecOutput;

/// The installed aura on a machine.
const AURA: &str = "/usr/local/bin/aura";
/// Where the hub's build waits beside it, by digest.
const BESIDE: &str = "/var/tmp/aura-checkpoint";

/// The hub's build beside the installed aura, digest `digest`.
fn beside_path(digest: &str) -> String {
    format!("{BESIDE}-{digest}")
}

/// Whether `output` says the aura that ran has no such subcommand: it is
/// older than checkpoints.
pub(super) fn lacks_subcommand(output: &ExecOutput) -> bool {
    String::from_utf8_lossy(&output.stderr).contains("unrecognized subcommand")
}

/// The report `output` printed.
///
/// # Errors
/// When it printed none: its aura can't checkpoint.
pub(super) fn read_report(output: &ExecOutput) -> Result<Report, Failed> {
    Report::parse(&output.stdout_text()).ok_or_else(|| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        let skip = stderr.chars().count().saturating_sub(300);
        let tail: String = stderr.chars().skip(skip).collect();
        Failed::new(
            FailKind::Other,
            format!(
                "its machine's aura can't checkpoint (exit {}; an update is due): {tail}",
                output.exit_code
            ),
        )
    })
}

impl CloudHub {
    /// Run `aura <args>` in `machine`'s workspace within `timeout` and
    /// read its report: with the installed aura, else, when that is too
    /// old, with the hub's build put beside it for `key` (the agent).
    pub(super) async fn run_aura(
        &self,
        machine: &str,
        key: &str,
        args: &str,
        timeout: Duration,
    ) -> Result<Report, Failed> {
        let output = self
            .exec_in_workspace(machine, &format!("{AURA} {args}"), timeout)
            .await?;
        if !lacks_subcommand(&output) {
            return read_report(&output);
        }
        let beside = self.build_beside(machine, key).await.map_err(|why| {
            tracing::warn!(%machine, %why, "an old node's aura can't checkpoint, and the hub's build couldn't be put beside it");
            Failed::new(
                FailKind::Other,
                format!("its machine's aura is older than checkpoints, and the hub's build couldn't be put beside it: {why}"),
            )
        })?;
        tracing::debug!(%machine, %beside, "checkpointing with the hub's build beside an old node's aura");
        let output = self
            .exec_in_workspace(machine, &format!("{beside} {args}"), timeout)
            .await?;
        read_report(&output)
    }

    /// The hub's build on `machine` beside its installed aura: put there
    /// unless it is already, under `key`'s update lock.
    ///
    /// # Errors
    /// Why it couldn't be: no cloud build here, one the machines can't
    /// run, or a failed upload or check.
    async fn build_beside(&self, machine: &str, key: &str) -> Result<String, String> {
        let binary = (self.snapshots.local_binary().await)
            .map_err(|err| format!("the hub's cloud build can't be read: {err}"))?
            .ok_or("the hub has no cloud build to give it")?;
        binary
            .ensure_loads_on_machines(&self.home)
            .map_err(|err| format!("the hub's cloud build can't run there: {err}"))?;
        let digest = build_digest(&binary.bytes);
        let path = beside_path(&digest);
        let lock = Arc::clone(self.updates.lock().entry(key.to_string()).or_default());
        let _one_at_a_time = lock.lock().await;
        let provider = self.fleet.provider();
        let there = provider
            .exec(machine, &format!("test -x {path}"), None, CHECK_LIMIT)
            .await
            .is_ok_and(|out| out.success());
        if !there {
            self.fleet
                .stage_beside(machine, (&binary.bytes, &digest), &path)
                .await
                .map_err(|err| err.to_string())?;
            tracing::info!(%machine, %path, "put the hub's build beside an old node's aura, for checkpoints");
        }
        Ok(path)
    }

    /// Run `command` in `machine`'s workspace within `timeout`.
    ///
    /// # Errors
    /// When the machine doesn't answer in time or can't be reached.
    pub(super) async fn exec_in_workspace(
        &self,
        machine: &str,
        command: &str,
        timeout: Duration,
    ) -> Result<ExecOutput, Failed> {
        let script = format!("cd \"{WORKSPACE_DIR}\" && {command}");
        let provider = self.fleet.provider();
        let ran = provider.exec(machine, &script, None, timeout);
        match tokio::time::timeout(timeout, ran).await {
            Err(_) => Err(Failed::new(
                FailKind::Network,
                format!("its machine didn't answer in {}s", timeout.as_secs()),
            )),
            Ok(Err(error)) => Err(Failed::new(
                FailKind::Network,
                format!("its machine can't be reached: {error}"),
            )),
            Ok(Ok(output)) => Ok(output),
        }
    }
}

/// Longest the look for the build beside may take.
const CHECK_LIMIT: Duration = Duration::from_secs(30);
