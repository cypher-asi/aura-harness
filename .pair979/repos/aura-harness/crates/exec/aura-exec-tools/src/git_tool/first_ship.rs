//! The first ship of a repo whose `origin` has no target yet: work made
//! on `main` itself moves to the agent's own branch before it ships.
//!
//! A clone of an empty GitHub repo checks out an unborn `main`, and an
//! agent's first commit often lands there. `main` only changes through
//! the merge queue, so `git_ship` would refuse it, and before this the
//! user had to push the first commit by hand. Instead, while `origin`
//! has neither that branch nor the queue's target, `git_ship` checks out
//! a new `aura/<task>-<code>` branch at `HEAD` (at the start commit,
//! [`aura_exec_merge_queue::start_commit`], when `HEAD` has no commit),
//! keeping the uncommitted work, and ships that branch. The merge queue
//! then creates the target from it as the first entry it lands
//! (`aura_exec_merge_queue`'s `integrate::first`), after its checks.
//!
//! ## Invariants
//!
//! - No agent ever pushes the target or a [`super::PROTECTED_BRANCHES`]
//!   branch: only the queue creates it, from a checked head.
//! - The move happens only when `HEAD` is on a protected branch or the
//!   queue's target, `origin` exists, and `ls-remote` shows `origin` has
//!   neither that branch nor the target. Every other case (no `origin`,
//!   either branch on `origin`, `origin` unreachable) leaves the
//!   workspace as it was, and `git_ship` refuses the branch as before.
//! - The new name is checked against the runtime's pin and the protected
//!   branches before anything is checked out.

use std::path::Path;
use std::time::Duration;

use tracing::info;

use super::branches::{agent_code, free_name, git_ok, task_branch};
use super::push::{remote_url, resolve_branch, REMOTE};
use super::{check_not_protected, check_not_queue_target, GitToolError, PushTarget, ShipRequest};

/// The task a moved first ship's branch is named after when the ship
/// names none.
const FIRST_TASK: &str = "first commit";
/// The code its branch gets when the runtime pinned no agent branch.
const NO_CODE: &str = "agent";

/// Where `HEAD` is.
struct Head {
    /// The branch `HEAD` is on.
    branch: String,
    /// The branch has no commit yet.
    unborn: bool,
}

/// Move the work of a first ship off the target (see the module docs):
/// the new branch, checked out; `None` when nothing moved.
///
/// # Errors
/// A git error reading `HEAD` or `origin`, or making the branch; the
/// pin refusing the new name.
pub(super) async fn move_off_unstarted_target(
    workspace: &Path,
    request: &ShipRequest<'_>,
) -> Result<Option<String>, GitToolError> {
    let timeout = request.timeout;
    let Some(head) = head_of(workspace, timeout).await? else {
        return Ok(None);
    };
    if !is_target(workspace, &head.branch).await {
        return Ok(None);
    }
    match remote_url(workspace, timeout).await {
        Ok(_) => {}
        Err(GitToolError::NoOrigin) => return Ok(None),
        Err(error) => return Err(error),
    }
    let network = request.push_policy.per_attempt_timeout;
    if origin_has_any(workspace, &[&head.branch, request.target], network).await? {
        return Ok(None);
    }
    let code = request
        .push
        .only_branch
        .and_then(agent_code)
        .unwrap_or(NO_CODE);
    let wanted = task_branch(request.task.unwrap_or(FIRST_TASK), code);
    let Some(name) = free_name(workspace, &wanted, &head.branch, network).await? else {
        return Ok(None);
    };
    let pushed = PushTarget {
        branch: Some(&name),
        ..request.push
    };
    resolve_branch(pushed, Some(&name))?;
    let start = if head.unborn {
        start_commit(workspace).await?
    } else {
        "HEAD".to_string()
    };
    git_ok(workspace, "checkout", &["-q", "-b", &name, &start], timeout).await?;
    info!(from = %head.branch, to = %name, unborn = head.unborn, target = request.target, "origin has no target yet: the first ship moved off it to the agent's branch");
    Ok(Some(name))
}

/// The branch `HEAD` is on and whether it has a commit, from `status
/// --porcelain=v2 --branch`, which reads an unborn branch too; `None`
/// when `HEAD` is detached.
async fn head_of(workspace: &Path, timeout: Duration) -> Result<Option<Head>, GitToolError> {
    let status = git_ok(
        workspace,
        "status",
        &["--porcelain=v2", "--branch", "--untracked-files=no"],
        timeout,
    )
    .await?;
    Ok(parse_head(&status))
}

/// [`head_of`]'s reading of the status `status`.
fn parse_head(status: &str) -> Option<Head> {
    let mut branch = None;
    let mut unborn = false;
    for line in status.lines() {
        if let Some(name) = line.strip_prefix("# branch.head ") {
            branch = Some(name.trim());
        } else if let Some(oid) = line.strip_prefix("# branch.oid ") {
            unborn = oid.trim() == "(initial)";
        }
    }
    let branch = branch.filter(|name| !name.is_empty() && *name != "(detached)")?;
    Some(Head {
        branch: branch.to_string(),
        unborn,
    })
}

/// Whether `branch` only changes through the merge queue: a protected
/// branch or the queue's target.
async fn is_target(workspace: &Path, branch: &str) -> bool {
    check_not_protected(branch).is_err() || check_not_queue_target(workspace, branch).await.is_err()
}

/// Whether `origin` has any of `branches`, as `ls-remote` lists them now.
async fn origin_has_any(
    workspace: &Path,
    branches: &[&str],
    timeout: Duration,
) -> Result<bool, GitToolError> {
    let refs: Vec<String> = branches
        .iter()
        .map(|branch| format!("refs/heads/{branch}"))
        .collect();
    let mut args = vec!["--heads", REMOTE];
    args.extend(refs.iter().map(String::as_str));
    let listed = git_ok(workspace, "ls-remote", &args, timeout).await?;
    Ok(lists_any(&listed, &refs))
}

/// Whether `ls-remote` output `listed` names one of `refs` exactly (its
/// patterns also match longer names ending the same way).
fn lists_any(listed: &str, refs: &[String]) -> bool {
    listed
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .any(|(_, name)| refs.iter().any(|wanted| name.trim() == wanted))
}

/// The start commit, written to the workspace's objects.
async fn start_commit(workspace: &Path) -> Result<String, GitToolError> {
    aura_exec_merge_queue::start_commit::start_commit(workspace)
        .await
        .map_err(|error| GitToolError::NonZeroExit {
            op: "commit-tree",
            exit_code: -1,
            stderr: error.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_is_read_born_unborn_or_detached() {
        let born = "# branch.oid 1234abcd\n# branch.head main\n";
        let head = parse_head(born).expect("on main");
        assert_eq!((head.branch.as_str(), head.unborn), ("main", false));
        let unborn = "# branch.oid (initial)\n# branch.head main\n";
        let head = parse_head(unborn).expect("on unborn main");
        assert_eq!((head.branch.as_str(), head.unborn), ("main", true));
        let detached = "# branch.oid 1234abcd\n# branch.head (detached)\n";
        assert!(parse_head(detached).is_none());
    }

    #[test]
    fn only_an_exact_ref_counts_as_listed() {
        let refs = vec!["refs/heads/main".to_string()];
        assert!(lists_any("abc\trefs/heads/main\n", &refs));
        assert!(!lists_any("abc\trefs/heads/aura/refs/heads/main\n", &refs));
        assert!(!lists_any("", &refs), "an empty repo");
    }
}
