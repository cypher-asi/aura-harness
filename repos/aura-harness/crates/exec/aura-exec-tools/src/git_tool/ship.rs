//! `git_ship_impl` — how an agent finishes a task: commit every change,
//! pull the merge queue's target branch into its own branch, push that
//! branch, and hand the push to the merge queue (the result's marker).
//!
//! Invariants:
//! - The shipped branch is never one of [`PROTECTED_BRANCHES`] or the
//!   queue's target; that is checked before anything is committed, so
//!   shipping from `main` changes nothing. The one exception moves the
//!   work rather than pushing `main`: while `origin` has neither that
//!   branch nor the target (an empty repo), the work is moved to the
//!   agent's own branch first and that ships ([`super::first_ship`]),
//!   and the merge queue creates the target from it.
//! - A pull that conflicts leaves no merge in progress (`merge --abort`)
//!   and pushes nothing; the agent's commit stays on its branch.
//! - Without `origin` nothing is fetched or pushed, and the local branch
//!   is still queued (a marker with `remote: None`), unless the
//!   workspace has a hub that publishes its branches ([`handoff`]): then
//!   the ship is queued from the hub's remote, or fails. A workspace a
//!   hub seeded runs the seeded commit's pre-ship check first.
//!
//! Every git step runs with a timeout: the local ones with
//! [`ShipRequest::timeout`], the fetch with the push policy's
//! per-attempt timeout, the push with the push policy. The whole ship
//! runs within [`SHIP_BUDGET`], below the agent loop's limit on one tool
//! call: the pre-ship check gets what is left of it after the time the
//! push needs ([`super::preship`]), so a long check is cut off with the
//! push still to come, instead of the tool call being dropped with
//! nothing pushed (ENG25's two 10-minute hangs on 2026-12-05).
//!
//! [`PROTECTED_BRANCHES`]: super::PROTECTED_BRANCHES

use std::path::Path;
use std::time::Duration;

use aura_exec_merge_queue::{QueuedPush, MERGE_QUEUE_KEY};
use tokio::time::Instant;
use tracing::{info, instrument};

mod completion;
mod handoff;

pub use handoff::{ShipHooks, ShipRelay};

use super::commit::git_commit_credited;
use super::executor::{head_commit, spawn_git, spawn_git_env};
use super::preship::PreshipHook;
use super::push::{
    check_branch_name, current_branch, git_push_impl, remote_url, resolve_branch, REMOTE,
};
use super::{GitToolError, PushPolicy, PushTarget, Pushed};
use completion::already_finished;

/// How [`Shipped::pulled`] starts when nothing was pulled.
const SKIPPED: &str = "skipped:";
/// [`Shipped::pulled`] of a workspace without `origin`.
const NO_ORIGIN: &str = "skipped: this workspace has no `origin` remote (the hub publishes a \
                         cloud machine's branch)";
/// The longest one `git_ship` takes, end to end. Below the agent loop's
/// limit on a tool call, which drops the call, push and all, when it
/// runs out: `MAX_TOOL_RUN` on the hub (`aura-app`) and `NODE_TOOL_RUN`
/// on a cloud node (`aura-node`), 10 minutes each (both tested).
pub const SHIP_BUDGET: Duration = Duration::from_secs(9 * 60);
/// The most of the budget kept back for the push, whatever its policy.
const PUSH_RESERVE_MAX: Duration = Duration::from_secs(2 * 60);

/// What a `git_ship` call asks for.
#[derive(Debug, Clone, Copy)]
pub struct ShipRequest<'a> {
    /// Commit message for the uncommitted changes.
    pub message: &'a str,
    /// Branch of `origin` merged in before the push (the queue's target).
    pub target: &'a str,
    /// What the push updates: the current branch, within the runtime's pin.
    pub push: PushTarget<'a>,
    /// Timeout of each local git step (`add`, `commit`, `merge`, ...).
    pub timeout: Duration,
    /// Budget of the network steps; `fetch` uses its per-attempt timeout.
    pub push_policy: PushPolicy,
    /// The task, naming the new branch when the current one was merged
    /// already ([`super::branches::follow_up_branch`])
    pub task: Option<&'a str>,
    /// Who gets credit for the commit ([`git_commit_credited`])
    pub credit: Option<&'a aura_core_types::commit_credit::CommitCredit>,
}

/// A finished `git_ship`.
#[derive(Debug, Clone)]
pub struct Shipped {
    /// Target already contains this head and the worktree is clean.
    pub clean_noop: bool,
    /// The commit of the uncommitted changes; `None` when there were none.
    pub commit: Option<String>,
    /// What the pull did: `merged origin/<target>`, `up to date` or
    /// `skipped: <why>`.
    pub pulled: String,
    /// The shipped branch.
    pub branch: String,
    /// The commit the shipped branch points at.
    pub head: String,
    /// The push; `None` when the workspace has no `origin`.
    pub pushed: Option<Pushed>,
    /// The remote the hub published the branch to, for a workspace
    /// without `origin` that has a hub ([`handoff`]).
    pub published: Option<String>,
    /// What the pre-ship check said when it passed
    /// ([`super::preship`]); `None` when the target names none.
    pub preship: Option<String>,
}

impl Shipped {
    /// The merge queue's marker for this ship.
    #[must_use]
    fn marker(&self) -> QueuedPush {
        self.pushed.as_ref().map_or_else(
            || QueuedPush {
                branch: self.branch.clone(),
                head: self.head.clone(),
                remote: self.published.clone(),
            },
            Pushed::marker,
        )
    }

    /// The tool result.
    pub(super) fn to_json(&self) -> serde_json::Value {
        if self.clean_noop {
            return serde_json::json!({"outcome": "clean_noop", "shipped": false, "pushed": false,
                "queued": false, "branch": self.branch, "head": self.head, "commit": self.commit});
        }
        serde_json::json!({
            "outcome": if self.pushed.is_some() || self.published.is_some() {
                "branch_published"
            } else { "branch_local" },
            "commit": self.commit,
            "pulled": self.pulled,
            "pushed": self.pushed.is_some() || self.published.is_some(),
            "branch": self.branch,
            "remote": self.pushed.as_ref().map(|pushed| pushed.remote.as_str())
                .or(self.published.as_deref()),
            "head": self.head,
            "preship": self.preship,
            MERGE_QUEUE_KEY: self.marker().to_json(),
            "queued": null,
            "queue_status": "unconfirmed",
        })
    }
}

/// Commit every change, merge `origin/<target>` into the current branch,
/// push the branch and report the push for the merge queue.
///
/// Fails before committing when the branch is protected, pinned away or
/// detached; fails with [`GitToolError::MergeConflict`] (after aborting
/// the merge) when the target conflicts with the branch, and with
/// [`GitToolError::ChangelogEdited`] before pushing when the branch edits
/// the changelog of a repo that keeps fragments ([`super::fragments`]),
/// and with [`GitToolError::PreshipFailed`] before pushing when the
/// target's pre-ship check fails on the merged branch ([`super::preship`]).
#[instrument(skip_all, fields(op = "ship", target = %request.target))]
pub async fn git_ship_impl(
    workspace: &Path,
    request: ShipRequest<'_>,
) -> Result<Shipped, GitToolError> {
    git_ship_within(workspace, request, SHIP_BUDGET).await
}

/// [`git_ship_impl`], with the pre-ship check run on the merge runner
/// through `hook` when there is one ([`super::preship`]).
///
/// # Errors
/// As [`git_ship_impl`].
pub async fn git_ship_with(
    workspace: &Path,
    request: ShipRequest<'_>,
    hook: Option<&dyn PreshipHook>,
) -> Result<Shipped, GitToolError> {
    let hooks = ShipHooks {
        preship: hook,
        relay: None,
    };
    git_ship_hooked(workspace, request, SHIP_BUDGET, hooks).await
}

/// [`git_ship_impl`] through `hooks`: the pre-ship check on the merge
/// runner, and a workspace without `origin` published by its hub.
///
/// # Errors
/// As [`git_ship_impl`], and [`GitToolError::NotPublished`] when the
/// relay could not publish the branch.
pub async fn git_ship_through(
    workspace: &Path,
    request: ShipRequest<'_>,
    hooks: ShipHooks<'_>,
) -> Result<Shipped, GitToolError> {
    git_ship_hooked(workspace, request, SHIP_BUDGET, hooks).await
}

/// [`git_ship_impl`] within `budget` instead of [`SHIP_BUDGET`].
///
/// # Errors
/// As [`git_ship_impl`].
pub(super) async fn git_ship_within(
    workspace: &Path,
    request: ShipRequest<'_>,
    budget: Duration,
) -> Result<Shipped, GitToolError> {
    git_ship_hooked(workspace, request, budget, ShipHooks::default()).await
}

/// [`git_ship_with`] within `budget`.
///
/// # Errors
/// As [`git_ship_impl`].
pub(super) async fn git_ship_hooked(
    workspace: &Path,
    request: ShipRequest<'_>,
    budget: Duration,
    hooks: ShipHooks<'_>,
) -> Result<Shipped, GitToolError> {
    let deadline = Instant::now() + budget;
    check_target_name(request.target)?;
    // Ships of one folder run one at a time: two at once would race on
    // its index and commit each other's half-staged work.
    let folder_lock = ship_lock(workspace);
    let _shipping = folder_lock.lock().await;
    let branch = branch_to_ship(workspace, &request).await?;
    let commit =
        git_commit_credited(workspace, request.message, request.credit, request.timeout).await?;
    if commit.is_none() {
        if let Some(done) = already_finished(workspace, &branch, &request).await? {
            return Ok(done);
        }
    }
    let branch = match follow_up(workspace, &branch, &request).await? {
        Some(moved) => moved,
        None => branch,
    };

    let has_origin = match remote_url(workspace, request.timeout).await {
        Ok(_) => true,
        Err(GitToolError::NoOrigin) => false,
        Err(err) => return Err(err),
    };
    if !has_origin {
        let work = (branch, commit);
        return handoff::ship_without_origin(workspace, work, &request, hooks.relay, deadline)
            .await;
    }

    ship_remote(workspace, branch, commit, &request, deadline, hooks.preship).await
}

/// Merge the remote branch and target, validate the result, and push it.
async fn ship_remote(
    workspace: &Path,
    branch: String,
    commit: Option<String>,
    request: &ShipRequest<'_>,
    deadline: Instant,
    hook: Option<&dyn PreshipHook>,
) -> Result<Shipped, GitToolError> {
    let own = pull_branch(workspace, &branch, request).await?;
    let pulled = pull_branch(workspace, request.target, request).await?;
    let preship = check_before_push(workspace, &branch, &pulled, request, deadline, hook).await?;
    let pulled = if own.starts_with("merged") {
        format!("{own}; {pulled}")
    } else {
        pulled
    };
    let pushed = git_push_impl(workspace, request.push, request.push_policy).await?;
    info!(branch = %pushed.branch, head = %pushed.head, %pulled, "shipped");
    Ok(Shipped {
        clean_noop: false,
        commit,
        pulled,
        branch: pushed.branch.clone(),
        head: pushed.head.clone(),
        pushed: Some(pushed),
        published: None,
        preship,
    })
}

/// The branch the ship commits on and pushes: the current one, after a
/// first ship's work moved off a target `origin` lacks
/// ([`super::first_ship`]); refused when it is protected, the queue's
/// target, pinned away or detached.
async fn branch_to_ship(
    workspace: &Path,
    request: &ShipRequest<'_>,
) -> Result<String, GitToolError> {
    super::first_ship::move_off_unstarted_target(workspace, request).await?;
    let current = current_branch(workspace, request.timeout).await?;
    let branch = resolve_branch(request.push, current.as_deref())?;
    super::check_not_queue_target(workspace, &branch).await?;
    Ok(branch)
}

/// What must hold before `branch`, merged with the target as `pulled`
/// says, is pushed: its changelog kept in fragments, and the target's
/// pre-ship check passing within what is left until `deadline` after the
/// push's reserve; returns how the check went. Nothing is checked when
/// the target wasn't pulled.
async fn check_before_push(
    workspace: &Path,
    branch: &str,
    pulled: &str,
    request: &ShipRequest<'_>,
    deadline: Instant,
    hook: Option<&dyn PreshipHook>,
) -> Result<Option<String>, GitToolError> {
    if pulled.starts_with(SKIPPED) {
        return Ok(None);
    }
    super::fragments::check_changelog(workspace, branch, request.timeout).await?;
    let left = deadline
        .saturating_duration_since(Instant::now())
        .saturating_sub(push_reserve(request.push_policy));
    super::preship::check_preship(
        workspace,
        branch,
        request.target,
        request.timeout,
        left,
        hook,
    )
    .await
}

/// The time kept back for the push: every attempt at its timeout, at
/// most [`PUSH_RESERVE_MAX`].
pub(super) fn push_reserve(policy: PushPolicy) -> Duration {
    policy
        .per_attempt_timeout
        .saturating_mul(policy.attempts.max(1))
        .min(PUSH_RESERVE_MAX)
}

/// The new branch a ship of follow-up work on a merged `branch` moves
/// to, checked against the pin; `None` when it stays.
async fn follow_up(
    workspace: &Path,
    branch: &str,
    request: &ShipRequest<'_>,
) -> Result<Option<String>, GitToolError> {
    if remote_url(workspace, request.timeout).await.is_err() {
        return Ok(None);
    }
    let allowed = |name: &str| {
        let target = PushTarget {
            branch: Some(name),
            ..request.push
        };
        resolve_branch(target, Some(name)).map(|_| ())
    };
    super::branches::follow_up_branch(
        workspace,
        branch,
        request.target,
        request.task,
        allowed,
        request.push_policy.per_attempt_timeout,
    )
    .await
}

/// The lock the ships of `workspace` take, one per folder in this
/// process.
fn ship_lock(workspace: &Path) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<
        std::sync::Mutex<
            std::collections::HashMap<std::path::PathBuf, std::sync::Arc<tokio::sync::Mutex<()>>>,
        >,
    > = std::sync::OnceLock::new();
    let locks = LOCKS.get_or_init(Default::default);
    let mut locks = locks
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::sync::Arc::clone(locks.entry(workspace.to_path_buf()).or_default())
}

/// The target goes into a refspec, so it must be a plain branch name.
fn check_target_name(target: &str) -> Result<(), GitToolError> {
    check_branch_name(target).map_err(|_| GitToolError::InvalidArg {
        name: "target",
        reason: format!("{target:?} is not a valid branch name"),
    })
}

/// Fetch `origin/<target>` and merge it into the current branch. An
/// `origin` without that branch skips the pull.
///
/// The ship pulls its own branch this way first: the merge queue puts
/// the merge it tested on a PR's branch, so a fix after a failed or
/// moved run would otherwise be refused as not a fast-forward.
async fn pull_branch(
    workspace: &Path,
    target: &str,
    request: &ShipRequest<'_>,
) -> Result<String, GitToolError> {
    let refspec = format!("refs/heads/{target}");
    let fetched = spawn_git(
        workspace,
        "fetch",
        &["--no-tags", REMOTE, &refspec],
        request.push_policy.per_attempt_timeout,
        "fetch",
    )
    .await?;
    if !fetched.status.success() {
        let stderr = String::from_utf8_lossy(&fetched.stderr).trim().to_string();
        if stderr
            .to_ascii_lowercase()
            .contains("couldn't find remote ref")
        {
            info!(%target, "origin has no target branch; not pulling");
            return Ok(format!("{SKIPPED} origin has no branch `{target}`"));
        }
        return Err(GitToolError::NonZeroExit {
            op: "fetch",
            exit_code: fetched.status.code().unwrap_or(-1),
            stderr,
        });
    }
    merge_fetched(workspace, target, request).await
}

/// Merge `FETCH_HEAD` into the current branch, as the ship's commit is
/// made where git has no identity ([`super::identity`]). On failure,
/// abort the merge and name the conflicted files.
async fn merge_fetched(
    workspace: &Path,
    target: &str,
    request: &ShipRequest<'_>,
) -> Result<String, GitToolError> {
    let timeout = request.timeout;
    let before = head_commit(workspace, timeout).await?;
    let stand_in = super::identity::stand_in(workspace, request.credit, timeout).await?;
    let env = super::identity::env(stand_in.as_ref());
    let args = ["--no-edit", "FETCH_HEAD"];
    let merged = spawn_git_env(workspace, "merge", &args, &env, timeout, "merge").await?;
    if merged.status.success() {
        // Files the branch added under a folder the target moved from the
        // top follow it, as git's own rename detection can't do.
        let mut how = String::new();
        aura_exec_merge_queue::moved_roots::after_merge(workspace, timeout, &mut how)
            .await
            .map_err(|e| GitToolError::NonZeroExit {
                op: "merge",
                exit_code: -1,
                stderr: e.to_string(),
            })?;
        let after = head_commit(workspace, timeout).await?;
        return Ok(if after == before {
            "up to date".to_string()
        } else {
            format!("merged origin/{target}")
        });
    }

    let files = abort_merge(workspace, timeout).await?;
    if files.is_empty() {
        return Err(GitToolError::NonZeroExit {
            op: "merge",
            exit_code: merged.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&merged.stderr).trim().to_string(),
        });
    }
    Err(GitToolError::MergeConflict {
        target: target.to_string(),
        files,
    })
}

/// Abort the merge a failed `git merge` left; returns the files it
/// conflicted in.
async fn abort_merge(workspace: &Path, timeout: Duration) -> Result<Vec<String>, GitToolError> {
    let conflicts = spawn_git(
        workspace,
        "diff",
        &["--name-only", "--diff-filter=U"],
        timeout,
        "diff --diff-filter=U",
    )
    .await?;
    let files = String::from_utf8_lossy(&conflicts.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    // A merge that stopped before starting (nothing to abort) makes
    // `--abort` fail; that is fine, the tree is as it was either way.
    let _aborted = spawn_git(workspace, "merge", &["--abort"], timeout, "merge --abort").await?;
    Ok(files)
}
