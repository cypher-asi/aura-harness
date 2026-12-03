//! Slowing down a branch that keeps failing, so a loop of pushes (an
//! agent shipping, failing and shipping again) can't flood the queue.
//!
//! ## Invariants
//!
//! - A branch's failures in a row count back from its newest finished
//!   entry to its last merge. With fewer than two, nothing waits.
//! - With two or more, its next entry starts no sooner than
//!   [`RETRY_BASE`] after the last failure finished, doubling with each
//!   failure more, never more than [`RETRY_CAP`].
//! - No push is lost: the entry waits in its place (a branch has one
//!   queued entry, so pushes in the meantime update it), and other
//!   branches' entries pass it.
//! - Nothing is stored: the wait is worked out from the entries.

use super::QueueState;
use crate::entry::MergeStatus;
use chrono::{DateTime, Duration, Utc};

/// The wait after a branch's second failure in a row.
pub const RETRY_BASE: Duration = Duration::minutes(1);

/// The longest a failing branch waits.
pub const RETRY_CAP: Duration = Duration::minutes(30);

/// Failures in a row before a branch waits at all.
const FREE_FAILURES: u32 = 1;

impl QueueState {
    /// When `branch`'s next entry may start, if it has to wait: it failed
    /// two or more times in a row since it last merged.
    #[must_use]
    pub fn retry_at(&self, branch: &str) -> Option<DateTime<Utc>> {
        let mut failures = 0u32;
        let mut last = None;
        let finished = self
            .entries
            .iter()
            .rev()
            .filter(|entry| entry.branch == branch && entry.status.is_finished());
        for entry in finished {
            if entry.status == MergeStatus::Merged {
                break;
            }
            failures += 1;
            last = last.max(entry.finished_at);
        }
        let extra = failures.checked_sub(FREE_FAILURES + 1)?;
        Some(last? + backoff(extra))
    }

    /// Whether `branch`'s entries must still wait at `now`.
    pub(super) fn is_throttled(&self, branch: &str, now: DateTime<Utc>) -> bool {
        self.retry_at(branch).is_some_and(|at| now < at)
    }

    /// The branches with a queued entry that must still wait at `now`.
    pub(super) fn throttled_branches(&self, now: DateTime<Utc>) -> Vec<String> {
        let mut throttled: Vec<String> = Vec::new();
        for entry in &self.entries {
            let queued = entry.status == MergeStatus::Queued;
            if queued && !throttled.contains(&entry.branch) && self.is_throttled(&entry.branch, now)
            {
                throttled.push(entry.branch.clone());
            }
        }
        throttled
    }

    /// What a push of `branch` at `now` is told while its branch waits:
    /// when it may start, and why.
    pub(crate) fn throttle_note(&self, branch: &str, now: DateTime<Utc>) -> Option<String> {
        let at = self.retry_at(branch).filter(|at| now < *at)?;
        let failures = self
            .entries
            .iter()
            .rev()
            .filter(|entry| entry.branch == branch && entry.status.is_finished())
            .take_while(|entry| entry.status == MergeStatus::Failed)
            .count();
        Some(format!(
            "waits until {} UTC: {branch} failed {failures} times in a row",
            at.format("%H:%M")
        ))
    }
}

/// The wait after `extra` failures past the first that waits.
fn backoff(extra: u32) -> Duration {
    let factor = 1i32.checked_shl(extra.min(16)).unwrap_or(i32::MAX);
    RETRY_BASE
        .checked_mul(factor)
        .map_or(RETRY_CAP, |wait| wait.min(RETRY_CAP))
}

#[cfg(test)]
mod tests;
