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
use std::process::{Command, Stdio};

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
    let tree = blocking_git(dir, &["mktree"], &[])?;
    blocking_git(dir, &commit_args(&tree), &env())
}

/// `git <args>` in `dir` with `env`, its trimmed standard output.
fn blocking_git(dir: &Path, args: &[&str], env: &[(String, String)]) -> Result<String, QueueError> {
    let command = args.first().copied().unwrap_or_default().to_string();
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| QueueError::Git {
            command: command.clone(),
            reason: format!("could not start git: {e}"),
        })?;
    if !output.status.success() {
        return Err(QueueError::Git {
            command,
            reason: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn init(dir: &Path) {
        let out = Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success());
    }

    fn refs(dir: &Path) -> String {
        let out = Command::new("git")
            .args(["for-each-ref"])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    #[tokio::test]
    async fn the_start_commit_has_one_id_in_every_repo_and_writes_no_ref() {
        let one = tempfile::tempdir().unwrap();
        let two = tempfile::tempdir().unwrap();
        init(one.path());
        init(two.path());
        let first = start_commit(one.path()).await.unwrap();
        let second = start_commit_blocking(two.path()).unwrap();
        assert_eq!(first, second, "the same commit in two fresh repos");
        assert_eq!(first.len(), 40, "{first}");
        assert_eq!(start_commit(one.path()).await.unwrap(), first, "again");
        assert!(refs(one.path()).is_empty(), "no ref written");
        assert!(refs(two.path()).is_empty(), "no ref written");
    }
}
