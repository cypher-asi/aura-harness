//! The queue's merge commit, made the same way every time (roadmap 3.4).
//!
//! `git merge`, the mechanical resolution of generated files
//! ([`crate::resolve`]) and the moved-roots fix ([`crate::moved_roots`])
//! only decide the merge's tree. [`restamp`] then writes the commit the
//! queue lands from that tree alone, so a run tried again (the target or
//! branch moved and came back, the run was cut off before its push, the
//! runner restarted) builds the very same commit id for the same target
//! tip and agent head.
//!
//! ## Invariants
//!
//! - The commit is a function of its tree, its parents, its message and
//!   who made it, and nothing else: the parents are always the base (the
//!   target's tip, or the batch chain so far) then the agent's head; the
//!   committer is always the queue, the author the entry's credited agent
//!   or the queue; both dates are the later of the two parents' committer
//!   times, never the clock; the message is [`merge_message`]'s, with its
//!   `Aura-Queue-Entry` trailer.
//! - It is never signed: a signature would differ run to run.

use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::git::{self, Options};
use aura_core_types::commit_credit::{CommitCredit, GitPerson};
use std::path::Path;
use std::time::Duration;

/// The merge commit's message for `entry`: its subject, the
/// `Aura-Queue-Entry` trailer naming the entry for good (a runner on a
/// fresh disk counts on from the highest, `runner/seed.rs`), and the
/// credit's `Co-authored-by` trailers.
pub(super) fn merge_message(entry: &MergeEntry, credit: Option<&CommitCredit>) -> String {
    let message = format!(
        "Merge {branch} ({id}) through the merge queue\n\n{trailer}: {id} {branch} {head}",
        branch = entry.branch,
        id = entry.id,
        head = entry.head,
        trailer = crate::state::ENTRY_TRAILER,
    );
    match credit {
        Some(credit) => credit.message(&message),
        None => message,
    }
}

/// What the merge commit is made of, beyond its tree.
pub(super) struct Stamp<'a> {
    /// The first parent: what the merge was made on
    pub base: &'a str,
    /// The second parent: the agent's head
    pub head: &'a str,
    /// [`merge_message`]
    pub message: &'a str,
    /// The author, when the entry credits one; else the queue
    pub author: Option<&'a GitPerson>,
}

/// Write the merge commit of `HEAD`'s tree in `worktree` as `stamp`
/// says, and move `HEAD` to it (`reset --soft`: the tree is the same).
/// Returns the commit.
///
/// # Errors
/// A git command failed: a parent is missing, or `HEAD` has no tree.
pub(super) async fn restamp(
    worktree: &Path,
    stamp: &Stamp<'_>,
    timeout: Duration,
) -> Result<String, QueueError> {
    let date = format!("@{} +0000", later_time(worktree, stamp, timeout).await?);
    let env = [
        ("GIT_AUTHOR_DATE".to_string(), date.clone()),
        ("GIT_COMMITTER_DATE".to_string(), date),
    ];
    let options = Options {
        author: stamp.author,
        login: None,
        env: &env,
    };
    let tree = git::ok(worktree, &["rev-parse", "HEAD^{tree}"], timeout).await?;
    let args = [
        "commit-tree",
        "--no-gpg-sign",
        &tree,
        "-p",
        stamp.base,
        "-p",
        stamp.head,
        "-m",
        stamp.message,
    ];
    let commit = git::ok_with(worktree, &args, timeout, options).await?;
    git::ok(worktree, &["reset", "--soft", &commit], timeout).await?;
    Ok(commit)
}

/// The later committer time of the two parents, in seconds since the
/// epoch: the newest moment the merge's inputs name.
async fn later_time(
    worktree: &Path,
    stamp: &Stamp<'_>,
    timeout: Duration,
) -> Result<i64, QueueError> {
    let args = [
        "log",
        "--no-walk=unsorted",
        "--format=%ct",
        stamp.base,
        stamp.head,
        "--",
    ];
    let listed = git::ok(worktree, &args, timeout).await?;
    listed
        .lines()
        .filter_map(|line| line.trim().parse::<i64>().ok())
        .max()
        .ok_or_else(|| QueueError::Git {
            command: "log".to_string(),
            reason: format!(
                "no committer time for {} or {}",
                crate::entry::short_sha(stamp.base),
                crate::entry::short_sha(stamp.head)
            ),
        })
}

#[cfg(test)]
mod tests;
