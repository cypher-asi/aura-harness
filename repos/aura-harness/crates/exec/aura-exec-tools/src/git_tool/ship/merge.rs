//! The merge a ship makes before it leaves: the target's newest commits
//! into the agent's branch.
//!
//! The ship's merge commit is made where git may have no identity
//! ([`crate::git_tool::identity`]). A merge that conflicts leaves no
//! merge in progress: it is aborted, and the branch is as it was.

use std::path::Path;
use std::time::Duration;

use super::ShipRequest;
use crate::git_tool::executor::{head_commit, spawn_git, spawn_git_env};
use crate::git_tool::{identity, GitToolError};

/// Merge `rev` (`FETCH_HEAD`, a ref or a commit) into the current
/// branch: whether the branch moved, or the files it conflicted in once
/// the merge was aborted.
///
/// # Errors
/// When git can't be run, or the merge fails without a conflict.
pub(super) async fn merge_rev(
    workspace: &Path,
    rev: &str,
    request: &ShipRequest<'_>,
) -> Result<Result<bool, Vec<String>>, GitToolError> {
    let timeout = request.timeout;
    let before = head_commit(workspace, timeout).await?;
    let stand_in = identity::stand_in(workspace, request.credit, timeout).await?;
    let env = identity::env(stand_in.as_ref());
    let args = ["--no-edit", rev];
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
        return Ok(Ok(after != before));
    }

    let files = abort_merge(workspace, timeout).await?;
    if files.is_empty() {
        return Err(GitToolError::NonZeroExit {
            op: "merge",
            exit_code: merged.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&merged.stderr).trim().to_string(),
        });
    }
    Ok(Err(files))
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
