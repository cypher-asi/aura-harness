//! What an entry's run tells its agent and the Queue tab beyond a line
//! of text: the PR it landed through, why it failed (the conflicted
//! files, the failing tests and their output), and why the queue holds.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A pull request on the forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrRef {
    /// GitHub's immutable GraphQL node ID, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    /// Its number in the repo (`#12`)
    pub number: u64,
    /// Its web page
    pub url: String,
}

impl PrRef {
    /// A PR recorded by number and page alone, as legacy records are:
    /// no node ID, so the Queue tab never links it.
    #[must_use]
    pub fn unverified(number: u64, url: impl Into<String>) -> Self {
        Self {
            node_id: None,
            number,
            url: url.into(),
        }
    }
}

/// What kind of problem stopped an entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// The branch conflicts with the target in files the queue can't
    /// settle on its own
    Conflict,
    /// The build or a test failed on the merge
    Check,
    /// The forge refused the merge (closed PR, protection, permissions)
    Refused,
    /// A person cancelled the entry. The branch and PR were left as they were.
    Cancelled,
    /// Anything else: a missing branch, a git error, a timeout
    #[default]
    Other,
}

/// Why an entry didn't merge.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// What kind of problem it was
    #[serde(default)]
    pub kind: FailureKind,
    /// One readable reason, as the entry's detail says it
    #[serde(default)]
    pub reason: String,
    /// Files that conflicted
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Tests that failed
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// The part of the output that shows the problem (a test's assertion
    /// or snapshot diff, else the end of the log)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    /// The PR the entry was landing through
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<PrRef>,
}

impl Failure {
    /// A failure of `kind` with `reason` and nothing else known.
    #[must_use]
    pub fn new(kind: FailureKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            reason: reason.into(),
            ..Self::default()
        }
    }
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self::new(FailureKind::Other, reason)
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Self::new(FailureKind::Other, reason)
    }
}

/// Why the queue stopped taking entries for a while. The entry that ran
/// into it goes back to its place, uncharged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    /// What is wrong, for the Queue tab and the reports
    pub reason: String,
    /// What kind of hold it is
    pub kind: HoldKind,
    /// When it started
    pub since: DateTime<Utc>,
    /// When the queue tries again regardless
    pub retry_at: DateTime<Utc>,
    /// The target's tip it was held at; a new tip ends the hold early
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_tip: Option<String>,
    /// Tests that fail on the plain target too
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// What those tests printed on the target
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    /// The target's commits since it last passed, newest first: what may
    /// have broken it
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suspects: Vec<Suspect>,
}

/// A commit on the target that may have broken it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suspect {
    /// The commit
    pub sha: String,
    /// Its author
    pub author: String,
    /// Its subject line
    pub subject: String,
}

/// What a [`Hold`] waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldKind {
    /// The forge (GitHub) couldn't be reached or refused the queue's
    /// credentials; nothing is wrong with the entry
    ForgeUnavailable,
    /// The target itself fails the checks. Only the entries that ran
    /// into it wait (parked until the target moves); others still run,
    /// so the fix can land.
    TargetBroken,
    /// Another queue of the repo holds the landing lease ([`crate::lease`]):
    /// this one lands nothing until it holds it again
    LeaseLost,
    /// The runner's machine or tools can't do the work (a check that
    /// can't start or link on the plain target too, a full disk, a git
    /// that won't run); nothing is wrong with the entry
    Runner,
    /// Entries of several branches in a row ended the same way, nothing
    /// landing between them ([`crate::QueueState::streak`]): the cause is
    /// shared, not any one branch's, and one owner fixes it
    Systemic,
    /// Written by a newer queue
    #[serde(other)]
    Unknown,
}

impl HoldKind {
    /// Its name, as a page writes it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ForgeUnavailable => "forge_unavailable",
            Self::TargetBroken => "target_broken",
            Self::LeaseLost => "lease_lost",
            Self::Runner => "runner",
            Self::Systemic => "systemic",
            Self::Unknown => "unknown",
        }
    }
}
