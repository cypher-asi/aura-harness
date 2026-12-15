//! The forge a repo's PRs live on (GitHub), as the queue uses it: find
//! or open a branch's PR, comment on it, set the queue's commit status,
//! and merge it pinned to the head the queue tested.
//!
//! ## Invariants
//!
//! - [`Forge::merge`] merges only when the PR's head is still the commit
//!   it is given: a head that moved is [`MergeOutcome::HeadMoved`], never
//!   a merge of something untested.
//! - Every call has a time limit ([`FORGE_TIMEOUT`] for [`GhForge`]).
//! - A forge that can't be reached or refuses the credentials says so
//!   with [`ForgeError::Unavailable`], which holds the queue rather than
//!   failing an entry that did nothing wrong.

use crate::report::PrRef;
use async_trait::async_trait;
use std::collections::BTreeSet;
use std::time::Duration;

pub(crate) mod destination;
mod gh;
mod origin;

pub use gh::{origin_slug, GhForge, RepoSlug, TokenSource};
pub use origin::{origin_key, origin_key_of};

/// Most open PRs one scan reads: one `gh pr list` call, a single page.
pub const SCAN_LIMIT: usize = 100;

/// How long one forge call may take.
pub const FORGE_TIMEOUT: Duration = Duration::from_secs(60);

/// The commit status context the queue sets on every head it tests.
/// Branch protection on the target that requires it keeps a hand merge
/// from skipping the queue's checks.
pub const STATUS_CONTEXT: &str = "aura/merge-queue";

/// Where a PR is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    /// Open, not merged
    Open,
    /// Closed without a merge: abandoned
    Closed,
    /// Merged
    Merged,
}

/// A PR as the forge has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    /// Its number and page
    pub pr: PrRef,
    /// Where it is in its life
    pub state: PrState,
    /// The commit its branch points at
    pub head: String,
    /// The commit its merge made, once merged
    pub merge_commit: Option<String>,
}

/// An open PR as the forge lists it, for the scan of PRs the queue never
/// heard of ([`crate::scan`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPull {
    /// Its number and page
    pub pr: PrRef,
    /// The branch it merges
    pub branch: String,
    /// The commit that branch points at
    pub head: String,
    /// Whether it is a draft
    pub draft: bool,
    /// Whether its branch is in another repository (a fork)
    pub fork: bool,
}

/// The PR a branch should land through.
#[derive(Debug, Clone, Copy)]
pub struct PrRequest<'a> {
    /// The branch it merges
    pub branch: &'a str,
    /// The branch it merges into
    pub target: &'a str,
    /// Its title, when the queue opens it
    pub title: &'a str,
    /// Its description, when the queue opens it
    pub body: &'a str,
}

/// A commit status's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    /// The queue is testing it
    Pending,
    /// Its merge passed the build and tests
    Success,
    /// It conflicted or failed a check
    Failure,
}

impl CheckState {
    /// The name the forge's API uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }
}

/// How a merge went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// Merged; the target holds `sha`, the forge's merge commit
    Merged {
        /// The merge commit
        sha: String,
    },
    /// The PR's head is no longer the tested one; it is `now`
    HeadMoved {
        /// The head the PR has now
        now: String,
    },
    /// The forge would not merge it, and why
    Refused(String),
}

/// Why a forge call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgeError {
    /// The forge can't be reached or the CLI is missing: not the
    /// entry's fault, so the queue waits
    #[error("GitHub is unavailable: {0}")]
    Unavailable(String),
    /// The call reached the forge and failed
    #[error("GitHub: {0}")]
    Failed(String),
}

/// External CI observed for one exact PR revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionChecks {
    /// GitHub is still preparing the current test merge; CI is not observable yet.
    Registering,
    /// Nothing external has registered (yet).
    Empty,
    /// At least one check has not finished.
    Pending(String),
    /// All observed checks have acceptable conclusions.
    Passed,
    /// A named check finished unsuccessfully: `<name>: <how>`
    /// ([`RevisionChecks::failed`]), or the name alone.
    Failed(String),
    /// The PR head or target no longer matches the tested revision.
    HeadMoved,
}

impl RevisionChecks {
    /// The read of check `name` that ended `how` (its conclusion, or its
    /// status's state).
    #[must_use]
    pub fn failed(name: &str, how: &str) -> Self {
        Self::Failed(format!("{name}: {how}"))
    }
}

/// The name of the check a [`RevisionChecks::Failed`] read says failed:
/// its text before the last `": "`, or all of it. GitHub's conclusions
/// and states never hold one.
#[must_use]
pub fn failed_check_name(failed: &str) -> &str {
    failed.rsplit_once(": ").map_or(failed, |(name, _)| name)
}

/// Which external checks a landing waits for
/// (`docs/merge-queue-runner.md`, "Which GitHub checks gate landing").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckGate {
    /// Every check suite, check run and commit status GitHub reports:
    /// the fallback when the target's required checks can't be read
    All,
    /// Only these, by check run name or commit status context: the
    /// checks the target's protection and rulesets require. One that
    /// neither the head nor the test merge reported is still pending.
    Required(BTreeSet<String>),
}

/// A forge the queue lands PRs through.
#[async_trait]
pub trait Forge: Send + Sync {
    /// The open PR of `request.branch` into `request.target`, opened when
    /// there is none.
    async fn open_or_find(&self, request: &PrRequest<'_>) -> Result<PullRequest, ForgeError>;

    /// The open PR of `branch` into `target`, if any. A read only: it
    /// never opens one, so it is safe for a branch with no commits
    /// beyond the target. The default finds none.
    async fn find_open(
        &self,
        branch: &str,
        target: &str,
    ) -> Result<Option<PullRequest>, ForgeError> {
        let _ = (branch, target);
        Ok(None)
    }

    /// The newest merged PR of `branch` into `target`, if any. A read: it
    /// tells a PR merged outside the queue (the merge button, a squash or
    /// a rebase) from a branch that is only gone or waiting. The caller
    /// compares its head with the commit it asks about: a branch name may
    /// have had earlier PRs. The default finds none.
    async fn merged_pr(
        &self,
        branch: &str,
        target: &str,
    ) -> Result<Option<PullRequest>, ForgeError> {
        let _ = (branch, target);
        Ok(None)
    }

    /// PR `number` as it is now.
    async fn pr(&self, number: u64) -> Result<PullRequest, ForgeError>;

    /// Read the external checks `gate` counts for the exact tested PR
    /// head and target SHA.
    async fn revision_checks(
        &self,
        number: u64,
        head: &str,
        base: &str,
        gate: &CheckGate,
    ) -> Result<RevisionChecks, ForgeError>;

    /// The checks branch `target`'s protection and rulesets require, by
    /// check run name or commit status context; empty when it requires
    /// none. An error when they can't be read: the caller then waits
    /// for every check rather than for none.
    async fn required_checks(&self, target: &str) -> Result<BTreeSet<String>, ForgeError>;

    /// How the check run or commit status `name` ended on commit `sha`,
    /// counting every run and status of that commit, whatever PR it ran
    /// for: the land step reads it on the target's tip when a required
    /// check failed on an entry, to tell a target that fails it already
    /// from an entry that broke it. `Empty` when the commit has none so
    /// named. The default reads none, for forges without one.
    async fn commit_check(&self, sha: &str, name: &str) -> Result<RevisionChecks, ForgeError> {
        let _ = (sha, name);
        Ok(RevisionChecks::Empty)
    }

    /// Comment `body` on PR `number`.
    async fn comment(&self, number: u64, body: &str) -> Result<(), ForgeError>;

    /// Close PR `number` without merging it, saying `body`.
    async fn close(&self, number: u64, body: &str) -> Result<(), ForgeError>;

    /// Set the queue's status ([`STATUS_CONTEXT`]) on commit `sha`.
    async fn set_status(&self, sha: &str, state: CheckState, text: &str) -> Result<(), ForgeError>;

    /// Merge PR `number` with a merge commit, only while its head is
    /// `head`.
    async fn merge(&self, number: u64, head: &str) -> Result<MergeOutcome, ForgeError>;

    /// The open PRs into `target`, at most [`SCAN_LIMIT`] of them, newest
    /// first. A read: the scan never writes through it. The default lists
    /// none, for forges without a listing.
    async fn open_pulls(&self, target: &str) -> Result<Vec<OpenPull>, ForgeError> {
        let _ = target;
        Ok(Vec::new())
    }

    /// Make `branch` the repo's default branch. The queue calls it once it
    /// created the target on a remote that had no branch but agents'
    /// (`integrate::first`): GitHub makes the first branch pushed to an
    /// empty repo its default, which there is an agent's branch. The
    /// default does nothing, for forges without one.
    async fn set_default_branch(&self, branch: &str) -> Result<(), ForgeError> {
        let _ = branch;
        Ok(())
    }
}
