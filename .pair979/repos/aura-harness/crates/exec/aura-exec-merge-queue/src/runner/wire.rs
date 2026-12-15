//! The runner's wire types: what the hub and the node send each other
//! over `/v1/queue/*`.

use crate::entry::{EntryId, MergeEntry, MergeRequest};
use crate::state::Enqueued;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What a runner runs: the hub's `POST /v1/queue/start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerSpec {
    /// Immutable GitHub repository ID supplied by the hub; absent in legacy specs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<u64>,
    /// The machine's clone of the repo
    pub repo: PathBuf,
    /// Where the queue's worktree, logs and cache live
    pub work: PathBuf,
    /// The remote the target and the lease are on (`origin`)
    pub remote: String,
    /// Who the runner holds the lease as (`runner:<machine>`)
    pub owner: String,
    /// Where its checks run: in the jail unless the hub says otherwise
    /// (a spec from before the jail, without the field, is jailed too)
    #[serde(default)]
    pub checks: CheckConfinement,
}

impl RunnerSpec {
    /// Whether `other` is this runner, its checks run either way.
    #[must_use]
    pub fn same_runner(&self, other: &Self) -> bool {
        let other = Self {
            checks: self.checks,
            ..other.clone()
        };
        *self == other
    }
}

/// Where a runner runs its checks ([`crate::checks::jail`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckConfinement {
    /// As the build user, in a systemd sandbox without network
    #[default]
    Jail,
    /// As the node's own user (`AURA_QUEUE_JAIL=0` on the hub), with the
    /// node's GitHub access in reach: only to keep a queue landing on a
    /// machine the jail can't run on
    Unconfined,
}

impl CheckConfinement {
    /// The jail checks run in, `None` unconfined.
    #[must_use]
    pub fn jail(self) -> Option<crate::checks::CheckJail> {
        match self {
            Self::Jail => Some(crate::checks::CheckJail::system()),
            Self::Unconfined => None,
        }
    }
}

/// The queue as a runner shows it: `GET /v1/queue/page`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerPage {
    /// The entries, oldest first
    pub entries: Vec<MergeEntry>,
    /// Finished entries older than these
    pub older: u64,
    /// Why the queue holds, when it does
    pub held: Option<String>,
    /// Who the runner holds the lease as
    pub owner: String,
    /// The hold itself, so the hub can tell the agents and report a
    /// broken target as if it had found it
    #[serde(default)]
    pub hold: Option<crate::report::Hold>,
    /// The hold made by hand, so the hub sees whether the runner follows
    /// its own ([`super::RunnerLink::poll`]); an older runner sends none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<crate::state::Paused>,
    /// A drain holds and no step runs ([`super::RunnerApi::drain`]): it
    /// may be replaced now without cutting off a run
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drained: bool,
    /// Its newest runs, newest first ([`crate::runs`]): an older runner
    /// sends none, and a record this side can't read is dropped alone
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::runs::lenient"
    )]
    pub recent_runs: Vec<crate::runs::RunRecord>,
    /// The repository ID this runner verifies before each write. A runner
    /// whose build predates the check sends none; the hub refuses to treat
    /// such a runner as bound to its repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<u64>,
    /// What its processor found the last time it looked for work, so the
    /// hub can say why an entry next in line doesn't start; an older
    /// runner sends none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claims: Option<crate::processor::ClaimNote>,
}

/// A drain the hub asks of its runner: `POST /v1/queue/drain`. A zero
/// hold ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainRequest {
    /// How long no step starts from now, unless asked again
    pub hold_secs: u64,
}

/// A push the hub sends its runner: `POST /v1/queue/entries`. On the
/// wire it is the [`MergeRequest`] alone. The runner names the entry
/// ([`EnqueueAnswer::id`]); the `id` an older hub sends beside it is
/// ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnqueueRequest {
    /// The push
    #[serde(flatten)]
    pub request: MergeRequest,
}

impl From<MergeRequest> for EnqueueRequest {
    fn from(request: MergeRequest) -> Self {
        Self { request }
    }
}

/// What queueing a push did: `POST /v1/queue/entries`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnqueueAnswer {
    /// The entry the push is in
    pub id: EntryId,
    /// `added`, `updated` or `duplicate`
    pub kind: String,
}

impl From<&Enqueued> for EnqueueAnswer {
    fn from(enqueued: &Enqueued) -> Self {
        let kind = match enqueued {
            Enqueued::Added(_) => "added",
            Enqueued::Updated(_) => "updated",
            Enqueued::Duplicate(_) => "duplicate",
        };
        Self {
            id: enqueued.id().clone(),
            kind: kind.to_string(),
        }
    }
}

/// An entry's changed files: `POST /v1/queue/files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesRecord {
    /// The entry
    pub id: EntryId,
    /// The head the files are of
    pub head: String,
    /// The files
    pub files: Vec<String>,
}

/// Entries another queue ran: `POST /v1/queue/handoff`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    /// Every entry the other queue has
    pub entries: Vec<MergeEntry>,
}

/// Why a call to a runner failed: it couldn't be reached, or it refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("merge queue runner: {0}")]
pub struct RunnerError(pub String);

/// A change by hand sent to a runner.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActRequest {
    /// The change
    pub action: crate::QueueAction,
    /// Who asked
    pub by: String,
    /// The branch and head of the entry it changes: an entry the hub
    /// queued while the runner was away has a provisional id there until
    /// the next mirror, so the runner finds the entry by these
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<(String, String)>,
}

/// What a runner made of a change by hand.
pub type ActAnswer = Result<crate::Acted, crate::Refused>;
