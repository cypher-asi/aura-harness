//! The start commit: the one root every member of a repo with no commit
//! yet branches from.
//!
//! A repo whose remote is empty, and whose folder has no commit either,
//! gives members nothing to start a branch at. Branches each started as
//! an orphan would share no history, and the second entry the queue lands
//! could not merge with the `main` the first one made. So each such
//! member starts at the **start commit**: an empty tree, message
//! [`MESSAGE`], author and committer [`NAME`] `<`[`EMAIL`]`>`, both dated
//! [`DATE`], unsigned. Every field is fixed, so git gives it the same id
//! in every repo of one object format, on every machine: local members,
//! cloud machines and the hub agree on it without sending it around. It
//! becomes the root of the target when the queue lands the first entry
//! (`integrate::first`).
//!
//! ## Invariants
//!
//! - Making it writes two objects (the empty tree and the commit) and
//!   nothing else: no ref, no index, no worktree file. It is safe in the
//!   user's own repo.
//! - Nothing from the environment changes it: the identity and dates are
//!   set for the one command, and signing is turned off on its line.

use crate::config::GIT_TIMEOUT;
use crate::error::QueueError;
use crate::git;
use std::path::Path;

/// The start commit's message.
pub const MESSAGE: &str = "Start";
/// The start commit's author and committer name.
pub const NAME: &str = "aura";
/// The start commit's author and committer email.
pub const EMAIL: &str = "aura@localhost";
/// The start commit's author and committer date.
pub const DATE: &str = "2025-01-01T00:00:00Z";

/// What the start commit's command runs with: the fixed identity and
/// dates, over anything the environment or the queue sets.
fn env() -> Vec<(String, String)> {
    [
        ("GIT_AUTHOR_NAME", NAME),
        ("GIT_AUTHOR_EMAIL", EMAIL),
        ("GIT_AUTHOR_DATE", DATE),
        ("GIT_COMMITTER_NAME", NAME),
        ("GIT_COMMITTER_EMAIL", EMAIL),
        ("GIT_COMMITTER_DATE", DATE),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect()
}

/// `commit-tree`'s arguments for the start commit on `tree`.
fn commit_args(tree: &str) -> [&str; 5] {
    ["commit-tree", "--no-gpg-sign", "-m", MESSAGE, tree]
}

/// Write the start commit in the repo `dir` is in and return its id.
///
/// # Errors
/// `dir` is in no repo, or git failed.
pub async fn start_commit(dir: &Path) -> Result<String, QueueError> {
    // `mktree` reads the tree's entries from stdin, which is empty.
    let tree = git::ok(dir, &["mktree"], GIT_TIMEOUT).await?;
    let env = env();
    let options = git::Options {
        env: &env,
        ..git::Options::default()
    };
    git::ok_with(dir, &commit_args(&tree), GIT_TIMEOUT, options).await
}

/// [`start_commit`], blocking: for callers on a blocking thread.
///
/// # Errors
/// As [`start_commit`].
pub fn start_commit_blocking(dir: &Path) -> Result<String, QueueError> {
    let tree = git::ok_blocking(dir, &["mktree"], &[])?;
    git::ok_blocking(dir, &commit_args(&tree), &env())
}

#[cfg(test)]
mod tests;
