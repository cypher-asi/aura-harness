//! The pre-ship check of a workspace its hub seeded, which has no
//! `origin`: a managed cloud machine's.
//!
//! Such a workspace can't fetch the target, so nothing is merged before
//! the ship and the check on `FETCH_HEAD` ([`super::check_preship`]) has
//! nothing to read. The commit the hub seeded ([`SEEDED_REF`]) stands in
//! for the target.
//!
//! # Invariants
//!
//! - The command is the one the seeded commit names, never the
//!   branch's: a branch can't turn off the check that gates it.
//! - It runs at the repository's top with [`BASE_ENV`] set to the seeded
//!   commit, so it checks what the branch changed since.
//! - Only the check's own verdict stops the ship. A check that could
//!   not start, that the shell could not run ([`NOT_RUNNABLE`]: the
//!   machine lacks a program it needs) or that ran out of time lets the
//!   ship go on, and the answer says which: the merge queue checks every
//!   entry, and a machine that can't build must still be able to ship.
//! - A workspace without [`SEEDED_REF`] (a local repository with no
//!   remote) is not checked.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aura_exec_merge_queue::{preship_in, run_check_on, CheckFailure, BASE_ENV, CONFIG_PATH};
use tracing::{info, warn};

use super::{first_line, rev_parse, skipped, turned_off, LOG_NAME, MIN_CHECK, PRESHIP_TIMEOUT};
use crate::git_tool::executor::spawn_git;
use crate::git_tool::GitToolError;

/// Where a seeded workspace keeps the commit its hub seeded it at.
const SEEDED_REF: &str = "refs/aura/hub-head";
/// What a shell exits with for a command it may not run, and for one it
/// can't find: the check never ran.
const NOT_RUNNABLE: [i32; 2] = [126, 127];
/// How every answer of a check that gave no verdict ends.
const ANYWAY: &str = "shipped anyway, the merge queue checks it";

/// Run the pre-ship check the commit `workspace` was seeded at names,
/// with `left` to finish: what it said when it passed or gave no
/// verdict, `None` when the workspace was not seeded or names no check.
///
/// # Errors
/// [`GitToolError::PreshipFailed`] when the check ran and failed; a git
/// error when the repository can't be read.
pub(in crate::git_tool) async fn check_preship_seeded(
    workspace: &Path,
    timeout: Duration,
    left: Duration,
) -> Result<Option<String>, GitToolError> {
    if turned_off() {
        return Ok(None);
    }
    let commit = format!("{SEEDED_REF}^{{commit}}");
    let verify = ["-q", "--verify", commit.as_str()];
    let Some(seeded) = shown(workspace, "rev-parse", &verify, timeout).await? else {
        return Ok(None);
    };
    let config = format!("{seeded}:{CONFIG_PATH}");
    let named = shown(workspace, "show", &[&config], timeout).await?;
    let Some(command) = named.as_deref().and_then(preship_in) else {
        return Ok(None);
    };
    let limit = PRESHIP_TIMEOUT.min(left);
    if limit < MIN_CHECK {
        return Ok(Some(skipped(&command, limit)));
    }
    let top = PathBuf::from(rev_parse(workspace, "--show-toplevel", timeout).await?);
    let git_dir = rev_parse(workspace, "--absolute-git-dir", timeout).await?;
    let log = Path::new(&git_dir).join(LOG_NAME);
    let started = Instant::now();
    let ran = run_seeded(&top, &command, limit, &log, &seeded).await;
    let secs = started.elapsed().as_secs();
    let at = seeded.get(..7).unwrap_or(&seeded);
    match ran {
        Ok(()) => {
            info!(%command, secs, outcome = "passed", "pre-ship check on a seeded workspace");
            Ok(Some(format!(
                "`{command}` passed in {secs}s on this machine, against the commit it was seeded \
                 at ({at})"
            )))
        }
        Err(failure) if gave_a_verdict(&failure) => {
            info!(%command, secs, outcome = "failed", "pre-ship check on a seeded workspace");
            Err(GitToolError::PreshipFailed {
                command,
                target: format!("the commit this machine was seeded at ({at})"),
                output: failure.reason,
            })
        }
        Err(failure) => {
            let said = no_verdict(&command, &failure, limit);
            warn!(%command, secs, %said, "pre-ship check on a seeded workspace gave no verdict; shipping anyway");
            Ok(Some(said))
        }
    }
}

/// A fresh namespace for the two phases of this command only. Never reuse an
/// inherited path, even when setup fails or an interrupted run left files.
async fn run_seeded(
    top: &Path,
    command: &str,
    limit: Duration,
    log: &Path,
    seeded: &str,
) -> Result<(), CheckFailure> {
    let scratch = std::env::temp_dir().join(format!("aura-seeded-{}", uuid::Uuid::new_v4()));
    let mut builder = tokio::fs::DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    let created = scratch.is_absolute() && builder.create(&scratch).await.is_ok();
    let dir = scratch.to_str().filter(|_| created).unwrap_or_default();
    let env = [
        (BASE_ENV.to_string(), seeded.to_string()),
        ("AURA_SEEDED_CHECK_DIR".to_string(), dir.to_string()),
    ];
    let result = run_check_on(top, command, limit, log, &env).await;
    if created {
        if let Err(error) = tokio::fs::remove_dir_all(&scratch).await {
            warn!(%error, "could not discard seeded check scratch directory");
        }
    }
    result
}

/// What `git <op> <args>` prints, trimmed; `None` when git ran and
/// failed (no such ref, no such file).
async fn shown(
    workspace: &Path,
    op: &'static str,
    args: &[&str],
    timeout: Duration,
) -> Result<Option<String>, GitToolError> {
    let out = spawn_git(workspace, op, args, timeout, op).await?;
    Ok(out
        .status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

/// Whether the check ran to its end and failed of its own accord.
fn gave_a_verdict(failure: &CheckFailure) -> bool {
    failure.exited
        && !failure
            .code
            .is_some_and(|code| NOT_RUNNABLE.contains(&code))
}

/// What the ship says of a check that gave no verdict.
fn no_verdict(command: &str, failure: &CheckFailure, limit: Duration) -> String {
    if failure.timed_out {
        return format!(
            "`{command}` did not finish within {}s on this machine ({}); {ANYWAY}",
            limit.as_secs(),
            first_line(&failure.reason)
        );
    }
    if let Some(code) = failure.code {
        let said = failure
            .reason
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty());
        return format!(
            "`{command}` could not run on this machine (exit {code}: {}); {ANYWAY}",
            said.unwrap_or_default().trim()
        );
    }
    format!(
        "`{command}` could not start on this machine ({}); {ANYWAY}",
        first_line(&failure.reason)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(reason: &str, exited: bool, code: Option<i32>) -> CheckFailure {
        CheckFailure {
            command: "make check".to_string(),
            reason: reason.to_string(),
            timed_out: false,
            exited,
            code,
        }
    }

    #[test]
    fn only_a_check_that_ran_and_failed_gives_a_verdict() {
        assert!(gave_a_verdict(&failure(
            "ended with exit 1:\nboom",
            true,
            Some(1)
        )));
        assert!(gave_a_verdict(&failure("ended with a signal:", true, None)));
        for code in NOT_RUNNABLE {
            assert!(!gave_a_verdict(&failure("ended", true, Some(code))));
        }
        assert!(!gave_a_verdict(&failure(
            "could not start: no sh",
            false,
            None
        )));
    }

    #[test]
    fn an_answer_without_a_verdict_says_which_and_that_it_shipped() {
        let limit = Duration::from_secs(420);
        let missing = failure(
            "ended with exit 127:\nsh: 1: cargo: not found\n",
            true,
            Some(127),
        );
        let said = no_verdict("make check", &missing, limit);
        assert!(said.contains("could not run on this machine (exit 127: sh: 1: cargo: not found)"));
        let slow = CheckFailure {
            timed_out: true,
            ..failure(
                "check timed out after 7m; its processes were killed.",
                false,
                None,
            )
        };
        let said = no_verdict("make check", &slow, limit);
        assert!(
            said.contains("did not finish within 420s on this machine"),
            "{said}"
        );
        let unstarted = failure("could not start: no such directory", false, None);
        for said in [said, no_verdict("make check", &unstarted, limit)] {
            assert!(said.ends_with(ANYWAY), "{said}");
        }
    }
}
