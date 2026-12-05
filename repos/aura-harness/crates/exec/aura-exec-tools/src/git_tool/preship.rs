//! `git_ship`'s pre-ship check: the build and tests the target's
//! `.aura/merge-queue.toml` names as `preship`, run on the agent's branch
//! as merged with the target, before anything is pushed.
//!
//! The queue tests batches of entries, and a batch with a failing entry
//! lands nothing and is narrowed down, so every entry that fails in the
//! queue costs every entry around it test runs. Failing here instead, on
//! the agent's own machine, keeps the queue's batches passing.
//!
//! - The command comes from the fetched target (`FETCH_HEAD`), never
//!   from the branch: a branch can't turn off the check that gates it.
//! - It runs at the repository's top with [`BASE_ENV`] set to the
//!   target, so `.aura/queue-check.sh` checks only what the branch
//!   changes, and stops at the first failing test.
//! - It runs with a timeout of its own: [`PRESHIP_TIMEOUT`], or what is
//!   left of the ship's budget after the push's reserve when that is less
//!   (`ship.rs`, [`super::SHIP_BUDGET`]); dropping it, or running out,
//!   kills its process group. With no time left it isn't started.
//! - Only the check's own verdict blocks the ship: a check that ran and
//!   failed. One that times out, or can't be started or waited for, lets
//!   the ship go on with a warning in its answer, since the queue still
//!   checks every entry; a slow or broken machine doesn't stop an agent
//!   from shipping (`docs/merge-queue-reliability.md`, Decisions).
//! - [`OFF_ENV`]`=0` turns it off, for a machine that can't build.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aura_exec_merge_queue::{preship_in, run_check_on, BASE_ENV, CONFIG_PATH};
use tracing::{info, warn};

use super::executor::spawn_git;
use super::GitToolError;

/// Longest a pre-ship check may run.
pub(super) const PRESHIP_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// The least time a pre-ship check is started with: one given less is
/// skipped, as it couldn't build anything.
const MIN_CHECK: Duration = Duration::from_secs(1);
/// `0` turns the pre-ship check off.
pub(super) const OFF_ENV: &str = "AURA_PRESHIP";
/// Where the check's output goes, in the workspace's git dir.
const LOG_NAME: &str = "aura-preship.log";

/// Run the pre-ship check the fetched `target` names on `workspace`'s
/// branch: what it said when it passed or couldn't finish, `None` when
/// the target names none.
///
/// # Errors
/// [`GitToolError::PreshipFailed`] when the check fails; a git error
/// when the repository can't be read.
pub(super) async fn check_preship(
    workspace: &Path,
    target: &str,
    timeout: Duration,
    left: Duration,
) -> Result<Option<String>, GitToolError> {
    check_preship_within(workspace, target, timeout, PRESHIP_TIMEOUT.min(left)).await
}

/// [`check_preship`] with the check given `limit` to finish; one given
/// less than [`MIN_CHECK`] isn't started.
///
/// # Errors
/// As [`check_preship`].
pub(super) async fn check_preship_within(
    workspace: &Path,
    target: &str,
    timeout: Duration,
    limit: Duration,
) -> Result<Option<String>, GitToolError> {
    if std::env::var(OFF_ENV).is_ok_and(|set| set.trim() == "0") {
        return Ok(None);
    }
    let spec = format!("FETCH_HEAD:{CONFIG_PATH}");
    let shown = spawn_git(workspace, "show", &[&spec], timeout, "show").await?;
    if !shown.status.success() {
        return Ok(None);
    }
    let Some(command) = preship_in(&String::from_utf8_lossy(&shown.stdout)) else {
        return Ok(None);
    };
    if limit < MIN_CHECK {
        warn!(%command, limit_secs = limit.as_secs(), "no time left for the pre-ship check; shipping anyway");
        return Ok(Some(format!(
            "`{command}` skipped: the ship had no time left for it; shipped anyway, the merge queue checks it"
        )));
    }
    let base = rev_parse(workspace, "FETCH_HEAD", timeout).await?;
    let top = PathBuf::from(rev_parse(workspace, "--show-toplevel", timeout).await?);
    let git_dir = rev_parse(workspace, "--absolute-git-dir", timeout).await?;
    let log = Path::new(&git_dir).join(LOG_NAME);
    let env = [(BASE_ENV.to_string(), base)];
    let started = Instant::now();
    let ran = run_check_on(&top, &command, limit, &log, &env).await;
    let secs = started.elapsed().as_secs();
    match ran {
        Ok(()) => {
            info!(%command, secs, outcome = "passed", "pre-ship check");
            Ok(Some(format!("`{command}` passed in {secs}s")))
        }
        Err(failure) if !failure.exited => {
            warn!(%command, secs, timed_out = failure.timed_out, reason = %first_line(&failure.reason), "pre-ship check did not finish; shipping anyway");
            Ok(Some(format!(
                "`{command}` did not finish within {}s ({}); shipped anyway, the merge queue checks it",
                limit.as_secs(),
                first_line(&failure.reason)
            )))
        }
        Err(failure) => {
            info!(%command, secs, outcome = "failed", "pre-ship check");
            Err(GitToolError::PreshipFailed {
                command,
                target: target.to_string(),
                output: failure.reason,
            })
        }
    }
}

/// The first line of `text`.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// What `git rev-parse <arg>` prints, trimmed; it must succeed.
async fn rev_parse(workspace: &Path, arg: &str, timeout: Duration) -> Result<String, GitToolError> {
    let out = spawn_git(workspace, "rev-parse", &[arg], timeout, "rev-parse").await?;
    if !out.status.success() {
        return Err(GitToolError::NonZeroExit {
            op: "rev-parse",
            exit_code: out.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
