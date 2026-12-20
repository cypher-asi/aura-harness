//! [`GitToolError`]: what the `git_*` tools fail with, and how each
//! failure reads as a [`ToolError`].

use std::time::Duration;

use thiserror::Error;

use crate::error::ToolError;

/// Errors surfaced from the `git_*` tools.
///
/// Kept as a dedicated `thiserror` enum so `aura-exec-tools` stays free of
/// `anyhow` (per crate rules) and callers can match on specific
/// failure modes without string-matching.
#[derive(Debug, Error)]
pub enum GitToolError {
    #[error("git subcommand '{0}' is not on the allow-list (add, commit, push)")]
    DisallowedSubcommand(String),

    /// The workspace has no `.git` of its own: git would find the
    /// checkout around it. Nothing was committed, pushed or branched.
    #[error(
        "{workspace} is not a git checkout of its own (it has no .git), so nothing was \
         committed, pushed or branched: git there would reach the checkout around it. Work \
         in your own worktree or clone, or ask the coordinator for one"
    )]
    NotOwnCheckout { workspace: String },

    /// The workspace is the user's own checkout. Nothing was committed,
    /// pushed or branched.
    #[error(
        "{workspace} is the user's own checkout, which agents never commit, push or branch \
         in: other work sits there uncommitted. Nothing was done. Work in your own worktree \
         (your channel block names it), or ask the coordinator for one"
    )]
    SharedCheckout { workspace: String },

    #[error("missing required argument: {0}")]
    MissingArg(&'static str),

    #[error("invalid argument {name}: {reason}")]
    InvalidArg { name: &'static str, reason: String },

    #[error("git {op} failed with exit code {exit_code}: {stderr}")]
    NonZeroExit {
        op: &'static str,
        exit_code: i32,
        stderr: String,
    },

    #[error("git {0} timed out after {1:?}")]
    Timeout(&'static str, Duration),

    #[error("failed to spawn git {0}: {1}")]
    Spawn(&'static str, std::io::Error),

    /// The workspace has no `origin` to push to.
    #[error(
        "this workspace has no `origin` remote, so nothing can be pushed from here. On a \
         cloud machine call git_ship instead: it commits, and the hub takes the branch, \
         publishes it and queues it"
    )]
    NoOrigin,

    /// `origin`'s copy of a branch published for a cloud machine
    /// ([`super::relay`]) holds commits the machine's branch lacks that
    /// are not merges, so replacing it would drop them. Nothing was pushed.
    #[error(
        "`{branch}` on origin has commits this branch lacks ({}), so publishing it would \
         drop them; nothing was pushed. Ship this work on a new branch, or ask the \
         coordinator to take those commits off origin's branch",
        commits.join(", ")
    )]
    RemoteDiverged {
        branch: String,
        commits: Vec<String>,
    },

    /// A workspace without `origin` shipped through its hub
    /// ([`super::ShipRelay`]), and the hub did not publish the branch.
    /// The commit is on the branch; nothing was queued.
    #[error(
        "not shipped: commit {head} is on `{branch}` in this workspace only, and nothing was \
         queued. This machine has no `origin`; the app on the user's computer publishes its \
         branches, and it did not: {why}. Fix what that names and call git_ship again (the \
         commit is kept). If it says the app is not running or does not know the call, the \
         user has to start or update the app; say so in your report"
    )]
    NotPublished {
        branch: String,
        head: String,
        why: String,
    },

    /// `HEAD` is on no branch and no `branch` was given.
    #[error("HEAD is detached: pass `branch` to name the branch to push")]
    DetachedHead,

    /// The runtime pinned this workspace to one branch
    /// ([`crate::ToolConfig::push_branch`]) and the push named another.
    #[error(
        "this machine pushes only its own agent's branches (`{allowed}`, or another \
         `aura/<task>-<code>` with the same code; git_start_task makes one); pushing \
         `{branch}` is refused"
    )]
    BranchNotAllowed { branch: String, allowed: String },

    /// Starting a task's branch would leave work behind.
    #[error("not starting a new branch: {0}")]
    WorkLeftBehind(String),

    /// The push named a [`PROTECTED_BRANCHES`] branch, which only the
    /// merge queue updates.
    #[error(
        "`{branch}` only changes through the merge queue: push your own branch \
         (git_ship does it) and the queue merges it"
    )]
    ProtectedBranch { branch: String },

    /// `git_ship`'s merge of the target branch into the agent's branch
    /// conflicted; the merge was aborted, so the branch is as it was.
    #[error(
        "merging origin/{target} into your branch conflicts in: {}. The merge was aborted \
         and nothing was pushed. Merge {target} into your branch yourself, resolve the \
         conflicts, commit, and call git_ship again",
        files.join(", ")
    )]
    MergeConflict { target: String, files: Vec<String> },

    /// `git_ship`'s merge of the target's commits, as the hub sent them
    /// to a workspace without `origin`, conflicted; the merge was
    /// aborted, so the branch is as it was.
    #[error(
        "merging {target} as the hub sent it into your branch conflicts in: {}. The merge was \
         aborted and nothing was published. Run `git merge {reference}`, resolve the conflicts, \
         commit, and call git_ship again",
        files.join(", ")
    )]
    TargetConflict {
        target: String,
        reference: String,
        files: Vec<String>,
    },

    /// The branch edits a project's changelog
    /// (`repos/<project>/CHANGELOG.md`) in a repo that keeps that
    /// project's entries as fragments. Committed, not pushed.
    #[error(
        "not pushed: this repo keeps each project's changelog entries as fragment files \
         (repos/<project>/changelog.d/), and your branch edits a CHANGELOG.md, which makes every \
         parallel branch conflict. Move your entry into a new file {fragment} (a `### Title`, \
         then `##### Fixed`/`Added`/`Changed` and bullets), restore the changelog you edited \
         as the target branch has it (`git checkout origin/<target> -- \
         repos/<project>/CHANGELOG.md`), and call \
         git_ship again"
    )]
    ChangelogEdited { fragment: String },

    /// The pre-ship check the target's queue config names (`preship`)
    /// failed on the branch as merged with the target. Committed and
    /// merged, not pushed.
    #[error(
        "not pushed: the pre-ship check `{command}` (the `preship` of the repo's \
         .aura/merge-queue.toml) failed on your branch merged with {target}, so the merge \
         queue would fail it too. Fix what it reports, commit, and call git_ship again. Its \
         output ends: {output}"
    )]
    PreshipFailed {
        command: String,
        target: String,
        output: String,
    },

    /// The agent changed files that carry the hub's uncommitted work its
    /// cloud machine was seeded with, so they can't be committed without
    /// pushing that work too. Nothing was committed.
    #[error(
        "not committed: {} carry the hub's uncommitted changes this machine started with, and \
         you changed them too. Undo your edits to them, or ask the user to commit them on the \
         hub first, then commit again",
        files.join(", ")
    )]
    SeededHubChanges { files: Vec<String> },

    /// GitHub explicitly refused a workflow edit. The hint is local text,
    /// selected by the credential kind reported in the rejection.
    #[error("{0}")]
    WorkflowRejected(&'static str),

    /// The remote refused the credentials or they grant no access to
    /// the repository. Not retried.
    #[error(
        "push to {remote} was not authorized: {} (server reported: {stderr})",
        if *cloud {
            "check the git credential used for this remote and its repository access; if a GitHub App was expected, verify its installation"
        } else {
            "check your git credentials for this remote"
        }
    )]
    Unauthorized {
        remote: String,
        /// Pushed from a cloud machine (branch pinned, credential source unknown).
        cloud: bool,
        stderr: String,
    },

    /// The remote rejected the push because it could not persist the
    /// objects (out of disk, HTTP 507, disk quota exceeded, etc.).
    /// This is deliberately a non-retryable variant because retrying
    /// within the dev-loop's backoff window cannot heal remote
    /// storage — the operator must free space or redirect the remote
    /// before the next push attempt. Surfaced as a specific variant
    /// so the dev-loop can render an actionable recovery hint instead
    /// of a generic "push failed" message.
    #[error(
        "remote storage exhausted on git {op}; free space on the remote or switch remotes. \
         server reported: {stderr}"
    )]
    RemoteStorageExhausted { op: &'static str, stderr: String },
}

impl From<GitToolError> for ToolError {
    fn from(value: GitToolError) -> Self {
        match value {
            GitToolError::DisallowedSubcommand(s) => Self::CommandNotAllowed(s),
            GitToolError::MissingArg(name) => {
                Self::InvalidArguments(format!("missing required field '{name}'"))
            }
            GitToolError::InvalidArg { name, reason } => {
                Self::InvalidArguments(format!("{name}: {reason}"))
            }
            GitToolError::Timeout(_, d) => Self::CommandTimeout {
                timeout_ms: u64::try_from(d.as_millis()).unwrap_or(u64::MAX),
            },
            GitToolError::Spawn(_, e) => Self::Io(e),
            GitToolError::NonZeroExit {
                op,
                exit_code,
                stderr,
            } => Self::CommandFailed(format!("git {op} exited {exit_code}: {stderr}")),
            err @ (GitToolError::DetachedHead
            | GitToolError::BranchNotAllowed { .. }
            | GitToolError::ProtectedBranch { .. }) => Self::InvalidArguments(err.to_string()),
            err @ (GitToolError::NotOwnCheckout { .. } | GitToolError::SharedCheckout { .. }) => {
                Self::CommandFailed(err.to_string())
            }
            err @ (GitToolError::NoOrigin
            | GitToolError::Unauthorized { .. }
            | GitToolError::WorkflowRejected(_)
            | GitToolError::RemoteDiverged { .. }
            | GitToolError::NotPublished { .. }
            | GitToolError::MergeConflict { .. }
            | GitToolError::TargetConflict { .. }
            | GitToolError::WorkLeftBehind(_)
            | GitToolError::ChangelogEdited { .. }
            | GitToolError::PreshipFailed { .. }
            | GitToolError::SeededHubChanges { .. }) => Self::CommandFailed(err.to_string()),
            GitToolError::RemoteStorageExhausted { op, stderr } => Self::CommandFailed(format!(
                "git {op} failed: remote storage exhausted ({stderr}). \
                 Free space on the remote (or switch remotes) before retrying."
            )),
        }
    }
}
