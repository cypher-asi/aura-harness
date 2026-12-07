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
        if stderr.lines().any(|line| line == REFUSED) {
            return Failed::new(
                FailKind::Other,
                "its origin isn't the project's verified GitHub repository; nothing was pushed",
            );
        }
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

/// One `aura` command on a machine: where, for whom, and how long.
pub(super) struct AuraRun<'a> {
    /// The machine
    pub(super) machine: &'a str,
    /// Its agent (hex), or the machine for a kept one: the build-beside lock
    pub(super) key: &'a str,
    /// The arguments after `aura`
    pub(super) args: &'a str,
    /// The whole run's limit
    pub(super) timeout: Duration,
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
        // Placement and credential names stay stable. Only the verified binding
        // supplies a replacement destination; never infer one from the clone.
        let original = self
            .placements
            .lock()
            .agents
            .get(key)
            .filter(|p| p.machine == machine)
            .and_then(|p| p.repo.clone());
        let run = AuraRun {
            machine,
            key,
            args,
            timeout,
        };
        self.run_aura_on(&run, original.as_ref(), true).await
    }

    /// [`Self::run_aura`] for a machine whose repository is `original`
    /// (its origin checked against it before anything runs), retrying a
    /// refused login with that repository's token only when `lend`.
    pub(super) async fn run_aura_on(
        &self,
        run: &AuraRun<'_>,
        original: Option<&crate::github::RepoRef>,
        lend: bool,
    ) -> Result<Report, Failed> {
        let started = std::time::Instant::now();
        let binding = match original {
            Some(original) => self.repo_sync().binding(original).await.map_err(|_| {
                Failed::new(
                    FailKind::Other,
                    "can't read the verified repository binding",
                )
            })?,
            None => None,
        };
        let destination = binding.as_ref().map(|b| &b.canonical).or(original);
        let (binary, output) = self
            .first_attempt(run.machine, run.key, run.args, run.timeout, destination)
            .await?;
        let report = read_report(&output)?;
        if !lend || !matches!(&report, Report::Failed(f) if f.kind == FailKind::Auth) {
            return Ok(report);
        }
        let (Some(original), Some(destination)) = (original, destination) else {
            return Ok(report);
        };
        let secret = self.repo_sync().secret_name(original);
        let command = format!("{binary} {}", run.args);
        let Some(command) = authenticated_command(destination, &secret, &command) else {
            return Ok(report);
        };
        let Some(remaining) = run.timeout.checked_sub(started.elapsed()) else {
            return Ok(report);
        };
        let retry = self
            .exec_in_workspace(run.machine, &command, remaining)
            .await?;
        // Never surface raw output if the guard or helper setup failed.
        Ok(Report::parse(&retry.stdout_text()).unwrap_or(report))
    }

    async fn first_attempt(
        &self,
        machine: &str,
        key: &str,
        args: &str,
        timeout: Duration,
        destination: Option<&crate::github::RepoRef>,
    ) -> Result<(String, ExecOutput), Failed> {
        let invocation = |binary: &str| {
            let command = format!("{binary} {args}");
            match destination {
                Some(repo) => format!("{{\n{}\n{command}\n}}", origin_guard(repo)),
                None => command,
            }
        };
        let output = self
            .exec_in_workspace(machine, &invocation(AURA), timeout)
            .await?;
        let (binary, output) = if lacks_subcommand(&output) {
            let beside = self.build_beside(machine, key).await.map_err(|why| {
            tracing::warn!(%machine, %why, "an old node's aura can't checkpoint, and the hub's build couldn't be put beside it");
            Failed::new(
                FailKind::Other,
                format!("its machine's aura is older than checkpoints, and the hub's build couldn't be put beside it: {why}"),
            )
        })?;
            tracing::debug!(%machine, %beside, "checkpointing with the hub's build beside an old node's aura");
            let output = self
                .exec_in_workspace(machine, &invocation(&beside), timeout)
                .await?;
            (beside, output)
        } else {
            (AURA.to_string(), output)
        };
        Ok((binary, output))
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

/// Hold the refresh writer's clone lock from the destination check through
/// push and confirmation. A partially delivered rename must not use a stale URL.
fn origin_guard(repo: &crate::github::RepoRef) -> String {
    if crate::github::RepoRef::from_full_name(&repo.full_name()).as_ref() != Some(repo) {
        return "exit 1".into();
    }
    let url = repo.https_url();
    format!(
        r#"set -eu
refuse() {{ echo '{REFUSED}' >&2; exit 1; }}
exec 9>"$(git rev-parse --git-common-dir)/aura-repository.lock"
flock -s -w 60 9
expected='{url}'
# Preserve every output line, including an empty second destination.
fetch=$(git remote get-url --all origin && printf .)
push=$(git remote get-url --push --all origin && printf .)
[ "$push" = "$fetch" ] || refuse
case "$fetch" in
    "$(printf '%s\n.' "$expected")") actual=$expected ;;
    "$(printf '%s\n.' "${{expected%.git}}")") actual=${{expected%.git}} ;;
    *) refuse ;;
esac"#
    )
}

/// What the origin guard prints when it refuses a destination.
const REFUSED: &str = "aura: origin is not the verified repository; nothing was pushed";

/// A login shell sees boxd's current placeholders even without a running
/// node. Give git a read-only helper for this invocation; never interpolate
/// the value in command text, or let a rejected push erase the claim's store.
fn authenticated_command(
    repo: &crate::github::RepoRef,
    secret: &str,
    command: &str,
) -> Option<String> {
    let url = repo.https_url();
    if crate::github::RepoRef::from_remote(&url).as_ref() != Some(repo)
        || !crate::names::is_repo_secret(secret)
    {
        return None;
    }
    let guard = origin_guard(repo);
    let script = format!(
        r#"
set -eu
cd "$1"
{guard}
case "${{{secret}:-}}" in *[![:graph:]]*) exit 1 ;; bxds_?*) ;; *) exit 1 ;; esac
# Append helper settings; replacing inherited config could undo a URL rewrite
# between the guard and the command it authorized.
n=${{GIT_CONFIG_COUNT:-0}}
case "$n" in *[!0-9]*) exit 1 ;; esac
n=$((10#$n))
export GIT_CONFIG_COUNT=$((n+2)) GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=/bin/false
export "GIT_CONFIG_KEY_$n=credential.helper" "GIT_CONFIG_VALUE_$n="
export "GIT_CONFIG_KEY_$((n+1))=credential.$actual.helper"
export "GIT_CONFIG_VALUE_$((n+1))="'!f() {{ if [ "$1" = get ]; then printf "username=x-access-token\npassword=%s\n" "${secret}"; fi; }}; f'
exec {command}"#
    );
    Some(format!(
        "bash -lc '{}' checkpoint \"$PWD\"",
        script.replace('\'', "'\\''")
    ))
}

/// Longest the look for the build beside may take.
const CHECK_LIMIT: Duration = Duration::from_secs(30);
