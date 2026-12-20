//! `git_ship`'s pre-ship check: the build and tests the target's
//! `.aura/merge-queue.toml` names as `preship`, run on the agent's branch
//! as merged with the target, before anything is pushed.
//!
//! The queue tests batches of entries, and a batch with a failing entry
//! lands nothing and is narrowed down, so every entry that fails in the
//! queue costs every entry around it test runs. Failing before the push
//! instead keeps the queue's batches passing.
//!
//! - With a [`PreshipHook`] (the hub's, while the repo's merge runner is
//!   on) the check runs on the runner: the merged commit is pushed to its
//!   scratch ref ([`PreshipRequest::scratch_ref`], deleted afterwards)
//!   and the runner checks it with a warm cache of its own. This machine
//!   builds only when the runner can't be asked, and the answer says so.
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
//! - A workspace without `origin` that its hub seeded (a managed cloud
//!   machine's) is checked against the commit it was seeded at
//!   ([`seeded`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use aura_exec_merge_queue::runner::{PreshipAsk, PreshipRequest, PreshipState};
use aura_exec_merge_queue::{preship_in, run_check_on, BASE_ENV, CONFIG_PATH};
use tracing::{info, warn};

use super::executor::spawn_git;
use super::push::REMOTE;
use super::GitToolError;

mod seeded;
pub(super) use seeded::check_preship_seeded;

/// Has a pre-ship check run on the merge runner of a workspace's repo.
#[async_trait]
pub trait PreshipHook: Send + Sync {
    /// Check `request`'s commit on the runner of `workspace`'s repo within
    /// `limit`; [`PreshipAsk::Unavailable`] when that repo has no runner
    /// on, or it can't be asked.
    async fn check(
        &self,
        workspace: &Path,
        request: &PreshipRequest,
        limit: Duration,
    ) -> PreshipAsk;
}

/// Time kept back from a runner's check for pushing and deleting the
/// scratch ref and reading the last answer.
const REMOTE_MARGIN: Duration = Duration::from_secs(20);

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
/// `branch`, on the merge runner through `hook` when there is one: what
/// it said when it passed or couldn't finish, `None` when the target
/// names none.
///
/// # Errors
/// [`GitToolError::PreshipFailed`] when the check fails; a git error
/// when the repository can't be read.
pub(super) async fn check_preship(
    workspace: &Path,
    branch: &str,
    target: &str,
    timeout: Duration,
    left: Duration,
    hook: Option<&dyn PreshipHook>,
) -> Result<Option<String>, GitToolError> {
    let limit = PRESHIP_TIMEOUT.min(left);
    let Some(command) = command_of(workspace, timeout).await? else {
        return Ok(None);
    };
    if limit < MIN_CHECK {
        return Ok(Some(skipped(&command, limit)));
    }
    let Some(hook) = hook else {
        return check_here(workspace, target, timeout, limit, &command).await;
    };
    let asked_at = Instant::now();
    let why = match check_on_runner(workspace, branch, timeout, limit, hook).await? {
        Remote::Said(state) => return runner_answer(state, &command, target),
        Remote::Unavailable(why) => why,
    };
    warn!(%command, %why, "the merge runner can't check before the ship; checking on this computer");
    let limit = limit.saturating_sub(asked_at.elapsed());
    if limit < MIN_CHECK {
        return Ok(Some(skipped(&command, limit)));
    }
    let said = check_here(workspace, target, timeout, limit, &command).await?;
    Ok(said.map(|said| format!("{said} (checked on this computer: {why})")))
}

/// [`check_preship`] on this computer, with the check given `limit` to
/// finish; one given less than [`MIN_CHECK`] isn't started.
///
/// # Errors
/// As [`check_preship`].
#[cfg(test)]
pub(super) async fn check_preship_within(
    workspace: &Path,
    target: &str,
    timeout: Duration,
    limit: Duration,
) -> Result<Option<String>, GitToolError> {
    let Some(command) = command_of(workspace, timeout).await? else {
        return Ok(None);
    };
    if limit < MIN_CHECK {
        return Ok(Some(skipped(&command, limit)));
    }
    check_here(workspace, target, timeout, limit, &command).await
}

/// The fetched target's pre-ship command; `None` when it names none or
/// [`OFF_ENV`] turns the check off.
async fn command_of(workspace: &Path, timeout: Duration) -> Result<Option<String>, GitToolError> {
    if turned_off() {
        return Ok(None);
    }
    let spec = format!("FETCH_HEAD:{CONFIG_PATH}");
    let shown = spawn_git(workspace, "show", &[&spec], timeout, "show").await?;
    if !shown.status.success() {
        return Ok(None);
    }
    Ok(preship_in(&String::from_utf8_lossy(&shown.stdout)))
}

/// Whether [`OFF_ENV`] turns the check off.
fn turned_off() -> bool {
    std::env::var(OFF_ENV).is_ok_and(|set| set.trim() == "0")
}

/// What the ship says of a check it had no time left for.
fn skipped(command: &str, limit: Duration) -> String {
    warn!(%command, limit_secs = limit.as_secs(), "no time left for the pre-ship check; shipping anyway");
    format!(
        "`{command}` skipped: the ship had no time left for it; shipped anyway, the merge queue checks it"
    )
}

/// What asking the runner came to.
enum Remote {
    Said(PreshipState),
    Unavailable(String),
}

/// What the ship makes of the runner's verdict on `asked`: only a check
/// that ran and failed stops it.
fn runner_answer(
    state: PreshipState,
    asked: &str,
    target: &str,
) -> Result<Option<String>, GitToolError> {
    match state {
        PreshipState::Passed { command, secs } => {
            info!(%command, secs, outcome = "passed", "pre-ship check on the merge runner");
            Ok(Some(format!("`{command}` passed on the merge runner in {secs}s")))
        }
        PreshipState::Failed { command, output, secs } => {
            info!(%command, secs, outcome = "failed", "pre-ship check on the merge runner");
            Err(GitToolError::PreshipFailed {
                command,
                target: target.to_string(),
                output,
            })
        }
        PreshipState::NoCheck => Ok(None),
        PreshipState::Unfinished { reason } => {
            warn!(command = %asked, %reason, "pre-ship check on the merge runner did not finish; shipping anyway");
            Ok(Some(format!(
                "`{asked}` did not finish on the merge runner ({reason}); shipped anyway, the merge queue checks it"
            )))
        }
        PreshipState::Waiting | PreshipState::Running => Ok(Some(format!(
            "`{asked}` did not finish on the merge runner; shipped anyway, the merge queue checks it"
        ))),
    }
}

/// Push the merged commit to its scratch ref, have `hook` check it, and
/// delete the ref.
async fn check_on_runner(
    workspace: &Path,
    branch: &str,
    timeout: Duration,
    limit: Duration,
    hook: &dyn PreshipHook,
) -> Result<Remote, GitToolError> {
    let head = rev_parse(workspace, "HEAD", timeout).await?;
    let base = rev_parse(workspace, "FETCH_HEAD", timeout).await?;
    let reference = PreshipRequest::scratch_ref(branch);
    let refspec = format!("HEAD:{reference}");
    let pushed = spawn_git(
        workspace,
        "push",
        &["--force", REMOTE, &refspec],
        timeout,
        "push",
    )
    .await?;
    if !pushed.status.success() {
        let stderr = String::from_utf8_lossy(&pushed.stderr);
        return Ok(Remote::Unavailable(format!(
            "the merge runner couldn't be given the commit ({})",
            first_line(stderr.trim())
        )));
    }
    let request = PreshipRequest {
        branch: branch.to_string(),
        head,
        base,
        reference: reference.clone(),
        limit_secs: Some(limit.saturating_sub(REMOTE_MARGIN).max(MIN_CHECK).as_secs()),
    };
    let asked = hook.check(workspace, &request, limit).await;
    let deleted = spawn_git(
        workspace,
        "push",
        &[REMOTE, "--delete", &reference],
        timeout,
        "push",
    )
    .await;
    if !deleted.is_ok_and(|out| out.status.success()) {
        info!(%reference, "could not delete the pre-ship ref; the merge runner prunes it");
    }
    Ok(match asked {
        PreshipAsk::Done(state) => Remote::Said(state),
        PreshipAsk::Unavailable(why) => Remote::Unavailable(why),
    })
}

/// Run `command` on this computer, on the merged branch.
async fn check_here(
    workspace: &Path,
    target: &str,
    timeout: Duration,
    limit: Duration,
    command: &str,
) -> Result<Option<String>, GitToolError> {
    let command = command.to_string();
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
