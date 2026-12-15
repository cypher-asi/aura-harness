//! The run record: one JSON line per run of the queue, in
//! `merge-runs.jsonl` next to the queue file, so its failure rate and
//! causes can be measured from its own data
//! (`docs/merge-queue-reliability.md`, fix 4).
//!
//! A run is one try of the queue: an entry on its own, a batch, a
//! pipeline of batches or a round of a tree; each round narrowing down a
//! failed batch is a run of its own, numbered in [`RunRecord::round`].
//! A run cut off by a stop, a crash or a stall is recorded as
//! [`RunResult::Interrupted`] when its entries are put back.
//!
//! - [`attribute`]: how a run's end reads as an outcome and a cause.
//! - `store`: the file, bounded, read newest first.
//!
//! ## Invariants
//!
//! - Recording never fails a run: a write that fails is logged.
//! - A record stays small: it names at most `MOST_NAMED` tests and files,
//!   its reason is one line of at most `REASON_CHARS`, and its `output`
//!   is the end of what its failed step printed, cut as a failed check's
//!   reason is (`checks::tail`: 30 lines, 4,000 characters).
//! - A reader never fails on a record it doesn't know: every enum has an
//!   `unknown` variant, and a page's records decode one by one
//!   ([`lenient`]), so a newer runner never breaks an older hub.

pub(crate) mod attribute;
mod store;

pub(crate) use attribute::Verdict;
pub(crate) use store::RunStore;
pub use store::RUNS_FILE;

use crate::entry::{EntryId, MergeEntry};
use crate::live::StageMark;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};

/// Most tests or files a record names.
const MOST_NAMED: usize = 10;
/// Most characters of a record's reason.
const REASON_CHARS: usize = 300;

/// What kind of run it was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    /// One entry on its own
    #[default]
    Single,
    /// Several entries tested as one merge
    Batch,
    /// Several batches checked at once
    Pipeline,
    /// A round of a tree
    Tree,
    /// Written by a newer queue
    #[serde(other)]
    Unknown,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunResult {
    /// Every entry it tried landed
    Landed,
    /// Some landed, and a later batch failed
    Partly,
    /// Its entry failed (only an entry run on its own fails)
    Failed,
    /// A batch failed and is narrowed down; nothing failed yet
    Split,
    /// Its entries went back untested
    Requeued,
    /// Not the entries' fault: the queue holds
    Held,
    /// Cut off by a stop, a crash or a stall
    Interrupted,
    /// Written by a newer queue, or not known
    #[default]
    #[serde(other)]
    Unknown,
}

/// Why a run ended as it did: whose fault it was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunCause {
    /// Nothing went wrong
    Clean,
    /// It passed after a failing test passed when run again
    Flaky,
    /// The entry broke a check that passes on the target
    Entry,
    /// The entry conflicts with the target
    Conflict,
    /// The combination of a batch failed; its rounds name the culprit
    Batch,
    /// The target fails the checks on its own
    TargetBroken,
    /// GitHub couldn't be reached or refused the merge
    Forge,
    /// Another queue holds the landing lease
    Lease,
    /// The run passed its time limit
    Timeout,
    /// A step stalled and the run was cut off
    Stall,
    /// The queue's process stopped, restarted or crashed mid-run
    Restart,
    /// The runner was stopped for trouble (its machine watchdog)
    Runner,
    /// A person cancelled it
    Cancelled,
    /// A push from outside the queue: the target moved under the run, or
    /// some of its entries landed or lost their branch without it
    Outside,
    /// Anything else: a git error, a missing branch
    Other,
    /// Written by a newer queue, or not known
    #[default]
    #[serde(other)]
    Unknown,
}

impl RunCause {
    /// Its name, as the record writes it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Flaky => "flaky",
            Self::Entry => "entry",
            Self::Conflict => "conflict",
            Self::Batch => "batch",
            Self::TargetBroken => "target_broken",
            Self::Forge => "forge",
            Self::Lease => "lease",
            Self::Timeout => "timeout",
            Self::Stall => "stall",
            Self::Restart => "restart",
            Self::Runner => "runner",
            Self::Cancelled => "cancelled",
            Self::Outside => "outside",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }
}

impl RunResult {
    /// Its name, as the record writes it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Landed => "landed",
            Self::Partly => "partly",
            Self::Failed => "failed",
            Self::Split => "split",
            Self::Requeued => "requeued",
            Self::Held => "held",
            Self::Interrupted => "interrupted",
            Self::Unknown => "unknown",
        }
    }
}

impl RunKind {
    /// Its name, as the record writes it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Batch => "batch",
            Self::Pipeline => "pipeline",
            Self::Tree => "tree",
            Self::Unknown => "unknown",
        }
    }
}

/// One entry of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEntry {
    /// Its id in the queue that ran it
    pub id: EntryId,
    /// Its branch
    #[serde(default)]
    pub branch: String,
    /// Its head
    #[serde(default)]
    pub head: String,
    /// Its PR's number
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
    /// Its attempt this run was, counted from 1
    #[serde(default)]
    pub attempt: u32,
}

impl From<&MergeEntry> for RunEntry {
    fn from(entry: &MergeEntry) -> Self {
        Self {
            id: entry.id.clone(),
            branch: entry.branch.clone(),
            head: entry.head.clone(),
            pr: entry.pr.as_ref().map(|pr| pr.number),
            attempt: entry.attempts,
        }
    }
}

/// One run of the queue, as `merge-runs.jsonl` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    /// Its number in the file that recorded it, from 1
    #[serde(default)]
    pub seq: u64,
    /// The runner that ran it (its lease owner), on a copy mirrored from
    /// it; `None` for the queue's own runs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// What kind of run
    #[serde(default)]
    pub kind: RunKind,
    /// The round narrowing down a failed batch, from 1; `None` outside one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<u32>,
    /// Its entries, oldest first
    #[serde(default)]
    pub entries: Vec<RunEntry>,
    /// The target's tip it merged onto
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// The commit its checks ran on
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<String>,
    /// Whether it created the target: the remote had no branch to merge
    /// into yet, so its entry became the target as it was
    /// (`integrate::first`), with no `base`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub created_target: bool,
    /// The target's commit after it, when it landed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<String>,
    /// How many of its entries landed
    #[serde(default)]
    pub landed_entries: u32,
    /// When it started
    pub started_at: DateTime<Utc>,
    /// When it ended
    pub ended_at: DateTime<Utc>,
    /// How long it took, in milliseconds
    #[serde(default)]
    pub took_ms: u64,
    /// Its steps (merge, build, test, land), each with its times
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StageMark>,
    /// How it ended
    #[serde(default)]
    pub outcome: RunResult,
    /// Whose fault that was
    #[serde(default)]
    pub cause: RunCause,
    /// The tests that failed, or that were flaky
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// The files that conflicted
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Why, in a line
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// The end of what its failed step printed (a check's output, or what
    /// held the queue): its last lines, bounded as a failed check's reason
    /// quotes them; `None` when it printed nothing, or for a record from
    /// before it was kept
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

/// What the integrator saw during a run that the processor can't: the
/// commits it merged and tested, and the tests that turned out flaky.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunFacts {
    /// The target's tip it merged onto
    pub base: Option<String>,
    /// The commit its checks ran on
    pub merge: Option<String>,
    /// Whether it created the target on a remote that had none
    pub created_target: bool,
    /// Failing tests that passed when run again
    pub flaky: Vec<String>,
}

impl RunRecord {
    /// A run of `kind` of `entries` starting at `now`, in `round` of a
    /// narrowing; closed by [`Self::close`].
    pub(crate) fn begin(
        kind: RunKind,
        round: Option<u32>,
        entries: &[MergeEntry],
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            seq: 0,
            by: None,
            kind,
            round,
            entries: entries.iter().map(RunEntry::from).collect(),
            base: None,
            merge: None,
            created_target: false,
            landed: None,
            landed_entries: 0,
            started_at: now,
            ended_at: now,
            took_ms: 0,
            steps: Vec::new(),
            outcome: RunResult::Unknown,
            cause: RunCause::Unknown,
            tests: Vec::new(),
            files: Vec::new(),
            reason: String::new(),
            output: None,
        }
    }

    /// This run ended at `now` as `verdict` says, with what the
    /// integrator saw (`facts`) and its `steps`.
    #[must_use]
    pub(crate) fn close(
        mut self,
        verdict: Verdict,
        facts: RunFacts,
        steps: Vec<StageMark>,
        now: DateTime<Utc>,
    ) -> Self {
        self.base = facts.base;
        self.merge = facts.merge;
        self.created_target = facts.created_target;
        self.landed = verdict.landed;
        self.landed_entries = verdict.landed_entries;
        self.ended_at = now.max(self.started_at);
        self.took_ms =
            u64::try_from((self.ended_at - self.started_at).num_milliseconds()).unwrap_or(0);
        self.steps = steps;
        self.outcome = verdict.outcome;
        self.cause = verdict.cause;
        self.tests = verdict.tests.into_iter().take(MOST_NAMED).collect();
        self.files = verdict.files.into_iter().take(MOST_NAMED).collect();
        self.reason = first_line(&verdict.reason);
        self.output = verdict
            .output
            .map(|output| crate::checks::tail(&output))
            .filter(|output| !output.trim().is_empty());
        self
    }

    /// The key a mirrored copy is known by: who ran it, its number there,
    /// and when it started.
    pub(crate) fn key(&self) -> (Option<String>, u64, DateTime<Utc>) {
        (self.by.clone(), self.seq, self.started_at)
    }
}

/// The first line of `text`, cut to [`REASON_CHARS`].
fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(REASON_CHARS)
        .collect()
}

/// Decode a list of runs one record at a time, dropping each that
/// doesn't read (logged), so one bad record never fails a page. A
/// missing or `null` list is no runs.
///
/// # Errors
/// The value isn't a list at all.
pub fn lenient<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<RunRecord>, D::Error> {
    let values = Option::<Vec<serde_json::Value>>::deserialize(deserializer)?;
    Ok(values
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| match serde_json::from_value(value) {
            Ok(record) => Some(record),
            Err(error) => {
                tracing::debug!(%error, "Dropped a run record that doesn't read");
                None
            }
        })
        .collect())
}

#[cfg(test)]
mod tests;
