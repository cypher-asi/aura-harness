//! Where a new member branch starts.
//!
//! What is shipped first: `origin`'s merge queue target, else the local
//! target branch, else the repository's HEAD. A repository with none of
//! these has no commit at all (an empty remote, a fresh `git init`):
//! the member starts at the start commit
//! (`aura_exec_merge_queue::start_commit`) instead of working in the
//! user's folder, where it could not commit, as every git tool refuses
//! the user's own checkout. The start commit has one id in every repo,
//! so every member shares that root, and so does the target the merge
//! queue later makes from the first entry it lands: each later entry
//! merges onto it. Making it writes objects only, never a ref, so the
//! user's checkout stays on its unborn branch with its index and files
//! as they were.

use std::path::Path;

use super::git_out;
use crate::isolation::IsolationError;

/// Where a new member branch of the repository at `top` starts: what is
/// shipped, `origin`'s merge queue target, when the repository has it;
/// else the local target branch; else its HEAD; else, with no commit at
/// all, the start commit. Never the shared checkout's HEAD while either
/// target exists: that is often another member's task branch, with
/// commits `origin` lacks that the new member's ships would carry.
///
/// # Errors
/// [`IsolationError::Git`] when the repository has no commit and the
/// start commit can't be written.
pub(super) fn start_point(top: &Path) -> Result<String, IsolationError> {
    let target = queue_target(top);
    let shipped = [
        format!("refs/remotes/origin/{target}"),
        format!("refs/heads/{target}"),
        "HEAD".to_string(),
    ]
    .into_iter()
    .find(|reference| is_commit(top, reference));
    match shipped {
        Some(reference) => Ok(reference),
        None => start_commit(top),
    }
}

/// Whether `reference` names a commit in the repository at `top`.
fn is_commit(top: &Path, reference: &str) -> bool {
    let commit = format!("{reference}^{{commit}}");
    git_out(top, &["rev-parse", "--verify", "-q", &commit]).is_some()
}

/// The start commit, written to the repository at `top`'s objects.
fn start_commit(top: &Path) -> Result<String, IsolationError> {
    let commit = aura_exec_merge_queue::start_commit::start_commit_blocking(top)
        .map_err(|error| IsolationError::Git(format!("the start commit: {error}")))?;
    tracing::info!(top = %top.display(), %commit, "The repository has no commit yet; the member starts at the start commit");
    Ok(commit)
}

/// The merge queue target of the repository at `top`, as everything else
/// resolves it: the channel's setting, the committed config, else
/// origin's default branch (`aura_exec_merge_queue::resolve_target`).
fn queue_target(top: &Path) -> String {
    aura_exec_merge_queue::resolve_target_blocking(top)
}
