//! Holding the queue on a cause entries of several branches share: when
//! they end the same way in a row, the cause is no one branch's to fix.
//!
//! ## Invariants
//!
//! - A streak is the entries that ended the same way ([`Cause`]: the
//!   step, the failure's kind and its reason with numbers and commits
//!   left out) since the last landing. A landing ends it, and so does an
//!   entry that ends another way or in a way no streak takes: a
//!   conflict, a cancel, a failure in a step not known, a batch's stall.
//! - Causes are only ever compared whole: two endings are the same only
//!   when their [`Cause`]s are equal, so different causes never make one
//!   streak.
//! - Once entries of [`SYSTEMIC_BRANCHES`] branches are in it, each
//!   entry that ends that way goes back to its place uncharged and the
//!   queue holds ([`HoldKind::Systemic`]) until the target moves or
//!   [`SYSTEMIC_RETRY`] passed. The streak's earlier failures go back to
//!   wait with it, uncharged, unless their branch merged since or has
//!   another entry waiting or running.
//! - A streak's hold says the same each time it holds again, so it is
//!   one hold, reported once.

use super::{QueueState, RunOutcome};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::live::{Stage, StageMark};
use crate::report::{Failure, FailureKind, Hold, HoldKind};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// Branches whose entries end the same way in a row before the queue
/// holds on the cause.
pub const SYSTEMIC_BRANCHES: usize = 3;

/// How long a systemic hold waits for the target to move before the
/// queue tries an entry again.
pub const SYSTEMIC_RETRY: Duration = Duration::minutes(30);

/// How an entry's run ended, as streaks compare them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    /// The step it ended in
    pub stage: Stage,
    /// The failure's kind
    pub kind: FailureKind,
    /// The failure's first line, then its failing tests or else its
    /// output, each without numbers and commits ([`normalise_cause`])
    pub key: String,
}

/// The entries that ended the same way since the last landing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Streak {
    /// How they ended
    pub cause: Cause,
    /// Each branch whose entry ended so, in the order they did
    pub branches: Vec<String>,
    /// The entries that ended so
    pub entries: Vec<EntryId>,
    /// The hold it made, once it made one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
}

impl Cause {
    /// How `failure` ended a run whose steps were `stages`; `None` for an
    /// ending no streak takes.
    #[must_use]
    pub fn of(failure: &Failure, stages: &[StageMark]) -> Option<Self> {
        if matches!(failure.kind, FailureKind::Conflict | FailureKind::Cancelled) {
            return None;
        }
        let mut key = normalise_cause(first_line(&failure.reason));
        if failure.tests.is_empty() {
            if let Some(excerpt) = &failure.excerpt {
                key.push('\n');
                key.push_str(&normalise_cause(excerpt));
            }
        } else {
            let mut tests = failure.tests.clone();
            tests.sort();
            key.push_str("\ntests: ");
            key.push_str(&tests.join(" "));
        }
        Some(Self {
            stage: ended_in(stages)?,
            kind: failure.kind,
            key,
        })
    }
}

impl QueueState {
    /// `outcome` of the running entry `id` at `now`, as the streak has it:
    /// a landing ends the streak, and a failure that makes one systemic
    /// is a hold, taking the streak's earlier failures back with it.
    pub(super) fn judge(
        &mut self,
        id: &EntryId,
        outcome: RunOutcome,
        now: DateTime<Utc>,
    ) -> RunOutcome {
        let failure = match outcome {
            RunOutcome::Merged { .. } => {
                self.streak = None;
                return outcome;
            }
            RunOutcome::Failed(failure) => failure,
            other => return other,
        };
        let running = self
            .entries
            .iter_mut()
            .find(|entry| &entry.id == id && entry.status == MergeStatus::Running);
        let Some(entry) = running else {
            return RunOutcome::Failed(failure);
        };
        let cause = Cause::of(&failure, &entry.stages);
        let branch = entry.branch.clone();
        let Some(hold) = self.extend(cause, &branch, id, &failure, now) else {
            return RunOutcome::Failed(failure);
        };
        if let Some(entry) = self.entries.iter_mut().find(|entry| &entry.id == id) {
            entry.stages.clear();
        }
        self.take_back(&hold, now);
        RunOutcome::Held(hold)
    }

    /// The run of `cut`, the entries it left running, was cut off for
    /// stalling in `stage`, saying `why`, and recovered at `now`: add it
    /// to the streak, and hold as [`Self::judge`] does when that makes it
    /// systemic. Returns the hold.
    pub fn note_stall(
        &mut self,
        cut: &[MergeEntry],
        stage: Option<Stage>,
        why: &str,
        now: DateTime<Utc>,
    ) -> Option<Hold> {
        let [entry] = cut else {
            self.streak = None;
            return None;
        };
        let cause = stage.map(|stage| Cause {
            stage,
            kind: FailureKind::Other,
            key: normalise_cause(why),
        });
        let said = Failure::new(FailureKind::Other, why);
        let hold = self.extend(cause, &entry.branch, &entry.id, &said, now)?;
        let waiting = self
            .entries
            .iter_mut()
            .find(|e| e.id == entry.id && e.status == MergeStatus::Queued);
        if let Some(waiting) = waiting {
            waiting.attempts = waiting.attempts.saturating_sub(1);
            waiting.detail = Some(super::waiting_detail(&hold));
        }
        self.take_back(&hold, now);
        self.hold = Some(hold.clone());
        Some(hold)
    }

    /// Add entry `id` of `branch`, ended by `failure` for `cause`, to the
    /// streak, which starts again for a new cause and ends for none. The
    /// hold it makes at `now` once it spans [`SYSTEMIC_BRANCHES`]
    /// branches.
    fn extend(
        &mut self,
        cause: Option<Cause>,
        branch: &str,
        id: &EntryId,
        failure: &Failure,
        now: DateTime<Utc>,
    ) -> Option<Hold> {
        let Some(cause) = cause else {
            self.streak = None;
            return None;
        };
        let mut streak = match self.streak.take() {
            Some(streak) if streak.cause == cause => streak,
            _ => Streak {
                cause,
                branches: Vec::new(),
                entries: Vec::new(),
                hold: None,
            },
        };
        if !streak.branches.iter().any(|known| known == branch) {
            streak.branches.push(branch.to_string());
        }
        if !streak.entries.contains(id) {
            streak.entries.push(id.clone());
        }
        let hold = (streak.branches.len() >= SYSTEMIC_BRANCHES).then(|| {
            let first = streak.hold.get_or_insert_with(|| {
                systemic_hold(&streak.cause, &streak.branches, failure, now)
            });
            Hold {
                retry_at: now + SYSTEMIC_RETRY,
                target_tip: None,
                ..first.clone()
            }
        });
        self.streak = Some(streak);
        hold
    }

    /// Put the streak's failures back to wait on `hold` at `now`,
    /// uncharged, newest first: each that is still a failure to fix, of a
    /// branch with no other entry waiting or running.
    fn take_back(&mut self, hold: &Hold, now: DateTime<Utc>) {
        let Some(streak) = &self.streak else {
            return;
        };
        let ids = streak.entries.clone();
        for id in ids.iter().rev() {
            let Some(at) = self.entries.iter().position(|entry| &entry.id == id) else {
                continue;
            };
            let branch = &self.entries[at].branch;
            let busy = self
                .entries
                .iter()
                .any(|entry| &entry.branch == branch && !entry.status.is_finished());
            let entry = &mut self.entries[at];
            if busy || !entry.is_open_failure() {
                continue;
            }
            entry.status = MergeStatus::Queued;
            entry.finished_at = None;
            entry.started_at = None;
            entry.failure = None;
            entry.stages.clear();
            entry.attempts = entry.attempts.saturating_sub(1);
            entry.updated_at = Some(now);
            entry.detail = Some(super::waiting_detail(hold));
        }
    }
}

/// The hold a streak of `cause` over `branches` makes at `now`, ended by
/// `failure`: its tests and output say what the cause printed.
fn systemic_hold(
    cause: &Cause,
    branches: &[String],
    failure: &Failure,
    now: DateTime<Utc>,
) -> Hold {
    Hold {
        reason: format!(
            "entries of {} branches in a row ({}) ended the same way in the {} step, nothing \
             landing between them: {}",
            branches.len(),
            branches.join(", "),
            cause.stage.label(),
            first_line(&failure.reason)
        ),
        kind: HoldKind::Systemic,
        since: now,
        retry_at: now + SYSTEMIC_RETRY,
        target_tip: None,
        tests: failure.tests.clone(),
        excerpt: failure.excerpt.clone(),
        suspects: Vec::new(),
    }
}

/// The step a run whose steps were `stages` ended in: the one that
/// failed, else the one it was in, else its last.
fn ended_in(stages: &[StageMark]) -> Option<Stage> {
    let failed = stages.iter().rev().find(|mark| mark.passed == Some(false));
    let open = || stages.iter().rev().find(|mark| mark.ended_at.is_none());
    failed
        .or_else(open)
        .or(stages.last())
        .map(|mark| mark.stage)
}

/// The first line of `text`, trimmed.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default().trim()
}

/// `text` as causes compare it: lower case, each line's words single
/// spaced, blank lines dropped, commits as `<sha>` and numbers as `N`
/// but for an exit code.
pub fn normalise_cause(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut words = Vec::new();
        let mut keep_number = false;
        for word in line.split_whitespace() {
            let word = word.to_lowercase();
            words.push(if keep_number {
                word.clone()
            } else {
                normal_word(&word)
            });
            keep_number = matches!(word.as_str(), "exit" | "code" | "status");
        }
        if !words.is_empty() {
            lines.push(words.join(" "));
        }
    }
    lines.join("\n")
}

/// `word` with a commit in it as `<sha>` and each run of digits as `N`.
fn normal_word(word: &str) -> String {
    let core = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let is_sha = core.len() >= 7
        && core.chars().all(|c| c.is_ascii_hexdigit())
        && core.chars().any(|c| c.is_ascii_digit());
    if is_sha {
        return word.replacen(core, "<sha>", 1);
    }
    let mut out = String::with_capacity(word.len());
    let mut digits = false;
    for c in word.chars() {
        if c.is_ascii_digit() {
            if !digits {
                out.push('N');
            }
            digits = true;
        } else {
            out.push(c);
            digits = false;
        }
    }
    out
}

#[cfg(test)]
mod tests;
