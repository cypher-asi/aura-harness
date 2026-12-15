//! Where the git tools may commit, push and branch: only in a checkout
//! of the workspace's own, and, under a [`CheckoutGuard`], never in the
//! user's own checkout or on the merge queue's target.
//!
//! ## Invariants
//!
//! - A workspace without a `.git` of its own is refused by every tool,
//!   before git runs ([`GitToolError::NotOwnCheckout`]). The executor's
//!   `GIT_CEILING_DIRECTORIES` already keeps git from committing the
//!   checkout around such a folder; this says why, and what to do.
//! - Under a guard (the hub sets one for every channel agent), a
//!   workspace that is one of [`CheckoutGuard::shared`] is refused
//!   ([`GitToolError::SharedCheckout`]): another agent's uncommitted work
//!   sits there, and `git add -A` would commit it.
//! - Under a guard, nothing is committed while `HEAD` is on a
//!   [`super::PROTECTED_BRANCHES`] branch or the queue's target
//!   ([`GitToolError::ProtectedBranch`]). `git_ship` checks that itself,
//!   guarded or not, after moving a first ship's work off a target
//!   `origin` lacks ([`super::first_ship`]).
//! - Every refusal comes before anything is staged, committed, pushed or
//!   branched.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::push::current_branch;
use super::{check_not_protected, check_not_queue_target, GitToolError};

/// The checkouts an agent's git tools keep out of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckoutGuard {
    /// The user's own checkouts (repository tops): nothing is committed,
    /// pushed or branched from them. Compared canonically.
    pub shared: Vec<PathBuf>,
}

/// Refuse `workspace` when it has no `.git` of its own, or, under
/// `guard`, when it is one of the user's own checkouts.
pub(crate) fn check_workspace(
    workspace: &Path,
    guard: Option<&CheckoutGuard>,
) -> Result<(), GitToolError> {
    if !workspace.join(".git").exists() {
        return Err(GitToolError::NotOwnCheckout {
            workspace: workspace.display().to_string(),
        });
    }
    let Some(guard) = guard else {
        return Ok(());
    };
    let here = canonical(workspace);
    if guard.shared.iter().any(|shared| canonical(shared) == here) {
        return Err(GitToolError::SharedCheckout {
            workspace: workspace.display().to_string(),
        });
    }
    Ok(())
}

/// Under `guard`, refuse a commit while `HEAD` is on a protected branch
/// or the merge queue's target.
pub(crate) async fn check_commit_branch(
    workspace: &Path,
    guard: Option<&CheckoutGuard>,
    timeout: Duration,
) -> Result<(), GitToolError> {
    if guard.is_none() {
        return Ok(());
    }
    // An unborn `HEAD` can't be read as a branch name; it has no history
    // a commit could damage, and the commit reports what is wrong.
    let Ok(Some(branch)) = current_branch(workspace, timeout).await else {
        return Ok(());
    };
    check_not_protected(&branch)?;
    check_not_queue_target(workspace, &branch).await
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).map_or_else(
        |_| path.to_path_buf(),
        |path| crate::sandbox::strip_unc_prefix(&path),
    )
}

/// What a tool is about to do in its workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    /// Commit (and maybe push): the branch is checked too
    Commit,
    /// Push or branch only
    Other,
}

/// The checks of this module for a tool run in `ctx`'s workspace, under
/// its config's guard, done before the tool does anything.
pub(super) async fn check_tool(
    ctx: &crate::tool::ToolContext,
    act: Act,
) -> Result<(), crate::error::ToolError> {
    let workspace = ctx.sandbox.root();
    let guard = ctx.config.checkout_guard.as_ref();
    let checked = match check_workspace(workspace, guard) {
        Ok(()) if act == Act::Commit => {
            let timeout = super::sandbox::workspace_timeout(ctx);
            check_commit_branch(workspace, guard, timeout).await
        }
        other => other,
    };
    checked.map_err(Into::into)
}
