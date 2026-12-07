//! The commits a queued push brings: its branch's own commits since it
//! left the target, newest first, read once when the push is queued
//! ([`own_commits`], called by [`crate::overlap::scan_branch`] beside
//! the files it changes) and kept on its entry
//! ([`QueueState::record_commits`]), so a view of the queue shows them
//! without running git.
//!
//! ## Invariants
//!
//! - Only the branch's own commits count: first parents from the merge
//!   base on, merges left out, so a target merged into the branch adds
//!   none of its commits.
//! - At most [`SHOWN_COMMITS`] are kept, the newest; [`CommitLog::total`]
//!   counts them all.
//! - A log is recorded for the head it was read from only; a newer push
//!   of the entry waits for its own.

use crate::entry::{short_sha, EntryId};
use crate::error::QueueError;
use crate::git;
use crate::state::QueueState;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Most commits kept for one entry, the newest.
pub const SHOWN_COMMITS: usize = 10;
/// Most characters of a commit's subject kept.
const SUBJECT_CHARS: usize = 160;
/// What separates a commit's sha from its subject in the log read.
const SEPARATOR: char = '\u{1f}';

/// One commit of a queued branch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryCommit {
    /// Its short sha
    pub sha: String,
    /// Its subject line
    pub subject: String,
}

/// The commits a queued branch brings: the newest of them, and how many
/// there are in all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitLog {
    /// The newest [`SHOWN_COMMITS`] at most, newest first
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<EntryCommit>,
    /// How many commits the branch brings, those not shown too
    #[serde(default)]
    pub total: usize,
}

impl CommitLog {
    /// Whether nothing was recorded: no commit, none counted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total == 0 && self.shown.is_empty()
    }

    /// The log of `listed`, lines of `<sha><US><subject>` newest first as
    /// [`own_commits`] reads them, with `total` commits in all (never
    /// fewer than it lists).
    #[must_use]
    pub fn parse(listed: &str, total: usize) -> Self {
        let shown: Vec<EntryCommit> = listed
            .lines()
            .filter_map(|line| {
                let (sha, subject) = line.split_once(SEPARATOR)?;
                let sha = short_sha(sha.trim());
                (!sha.is_empty()).then(|| EntryCommit {
                    sha: sha.to_string(),
                    subject: subject.trim().chars().take(SUBJECT_CHARS).collect(),
                })
            })
            .take(SHOWN_COMMITS)
            .collect();
        Self {
            total: total.max(shown.len()),
            shown,
        }
    }
}

/// The commits `head`'s branch itself brings since it left `target`, in
/// the repo at `dir`: first parents from the merge base on, without
/// merges, the newest [`SHOWN_COMMITS`] read and all of them counted.
///
/// # Errors
/// git can't find the merge base or read the log.
pub(crate) async fn own_commits(
    dir: &Path,
    target: &str,
    head: &str,
    timeout: std::time::Duration,
) -> Result<CommitLog, QueueError> {
    let base = git::ok(dir, &["merge-base", target, head], timeout).await?;
    let range = format!("{base}..{head}");
    let own = ["--first-parent", "--no-merges"];
    let counted = git::ok(
        dir,
        &[&["rev-list", "--count"][..], &own, &[&range]].concat(),
        timeout,
    )
    .await?;
    let most = format!("--max-count={SHOWN_COMMITS}");
    let format = format!("--format=%H{SEPARATOR}%s");
    let listed = git::ok(
        dir,
        &[&["log"][..], &own, &[&most, &format, &range]].concat(),
        timeout,
    )
    .await?;
    Ok(CommitLog::parse(
        &listed,
        counted.trim().parse().unwrap_or(0),
    ))
}

impl QueueState {
    /// Record that entry `id` at `head` brings the commits of `log`.
    /// Returns whether it did: not when the entry is gone or was pushed
    /// again since.
    pub fn record_commits(&mut self, id: &EntryId, head: &str, log: CommitLog) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| &entry.id == id && entry.head == head)
        else {
            return false;
        };
        entry.commits = log;
        true
    }
}

#[cfg(test)]
mod tests;
