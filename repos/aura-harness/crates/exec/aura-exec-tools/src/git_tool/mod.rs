//! Git mutation tools (`git_commit`, `git_push`, `git_commit_push`,
//! `git_ship`).
//!
//! This module centralises every mutating `git` subprocess invocation
//! behind the kernel-mediated tool pipeline. See `docs/invariants.md` §1
//! (Sole External Gateway): spawning `git` with `add`, `commit`, or
//! `push` outside this module is a bug. Read-only git inspection
//! (`diff`, `status`, `log`) remains an [exception](../../../docs/invariants.md)
//! and lives in `aura-agent/src/git.rs`.
//!
//! Each tool in this module:
//! - Uses `tokio::process::Command` with a hard timeout.
//! - Operates strictly inside `ToolContext::sandbox.root()` — the kernel
//!   rooted workspace. No caller-supplied cwd is honored, and git never
//!   looks above the root for a repository: a root that isn't the top of
//!   its own repository fails instead of committing the checkout around it.
//! - Refuses, before git runs, a workspace without a `.git` of its own,
//!   and under a [`CheckoutGuard`] the user's own checkout and commits on
//!   the queue's target ([`mod@checkout`]).
//! - Restricts itself to the allow-listed subcommand (`add`, `commit`,
//!   `push`, `fetch` and `merge` for `git_ship`'s pull, plus the
//!   read-only helpers `diff --cached`, `rev-parse` and `remote get-url`
//!   used to implement commit and push).
//! - Never updates a [`PROTECTED_BRANCHES`] branch: the merge queue's
//!   target only changes through the queue.
//! - Takes no credentials as arguments: `git push` goes to `origin` and
//!   authenticates with git's own configuration (a credential helper or
//!   SSH key; on a cloud machine, the credential store its claim wrote,
//!   which holds only a placeholder).
//! - Scrubs credentials from structured tracing output.
//!
//! Tool availability is resolved by the kernel's tri-state policy
//! (`UserToolDefaults` plus optional `AgentToolPermissions`). Even when
//! these tools resolve to `on`, this module still enforces workspace
//! confinement, subcommand allowlists, timeouts, the runtime's pinned
//! push branch ([`crate::ToolConfig::push_branch`]) and credential
//! scrubbing.
//!
//! ## Layout (Phase 2b)
//!
//! - [`mod@executor`] — every `Command::new("git")` call site lives
//!   here. Owns the subcommand allowlist + timeout-wrapped `spawn_git`.
//! - [`mod@redact`] — `redact_url` (mask user-info in tracing output).
//! - [`mod@commit`] — `git_commit_impl` (`add -A`, `diff --cached`,
//!   `commit`, `rev-parse HEAD`).
//! - [`mod@error`] — [`GitToolError`] and how it reads as a `ToolError`.
//! - [`mod@push`] — `git_push_impl` plus the branch checks, the retry
//!   loop and the failure classifiers.
//! - [`mod@relay`] — `publish_branch`: the hub pushing a branch a cloud
//!   machine without `origin` shipped, from the project's own clone.
//! - [`mod@commit_push`] — `git_commit_push_impl` (the transactional
//!   commit-and-push pair the dev-loop relies on).
//! - [`mod@ship`] — `git_ship_impl` (commit, pull the target branch,
//!   push, queue: how an agent finishes a task).
//! - [`mod@first_ship`] — moving a first ship's work off `main` onto the
//!   agent's own branch while `origin` has no target yet.
//! - [`mod@sandbox`] — `ToolContext` bridging helpers
//!   (`workspace_timeout`, `push_policy_for`, `push_branch_for`,
//!   `str_arg`, `opt_str`, `opt_bool`).
//! - [`mod@tools`] — the commit and push `Tool` impls and their argument
//!   parsing and result shaping; [`mod@tools_ship`] holds `git_ship`'s.
//! - `tests` — unit tests for the helpers above; declared
//!   `#[cfg(test)] mod tests;` so the module path matches `super::*`.
//!
//! `mod.rs` keeps the public-facing surface: [`GitToolError`],
//! [`CommitInfo`], [`PushPolicy`], [`PushTarget`], [`Pushed`],
//! [`CommitPushOutcome`] and the `GIT_*_TOOL_NAMES` constants used by
//! the catalog. `pub use` re-exports the impl functions and the `Tool`
//! impls so the `aura_exec_tools::git_tool::git_push_impl` and
//! `aura_exec_tools::git_tool::GitPushTool` paths keep resolving.

use std::time::Duration;

use aura_exec_merge_queue::{QueuedPush, MERGE_QUEUE_KEY};
use serde::{Deserialize, Serialize};

mod branches;
mod checkout;
pub mod checkpoint;
mod commit;
mod commit_push;
mod error;
mod executor;
mod first_ship;
mod fragments;
mod identity;
mod preship;
mod push;
mod redact;
mod relay;
mod sandbox;
mod seed;
mod ship;
mod tools;
mod tools_checkpoint;
mod tools_ship;
mod tools_start;

#[cfg(test)]
mod tests;

pub use branches::{agent_code, allowed_by_pin, start_task_branch, task_branch, Started};
pub use checkout::CheckoutGuard;
pub use commit::{git_commit_credited, git_commit_impl};
pub use commit_push::git_commit_push_impl;
pub use error::GitToolError;
pub use preship::PreshipHook;
pub use push::git_push_impl;
pub use relay::{publish_branch, GithubGrant, Published};
pub use ship::{
    git_ship_impl, git_ship_through, git_ship_with, ShipHooks, ShipRelay, ShipRequest, Shipped,
    SHIP_BUDGET,
};
pub use tools::{GitCommitPushTool, GitCommitTool, GitPushTool};
pub use tools_checkpoint::{GitCheckpointTool, GIT_CHECKPOINT_TOOL_NAME};
pub use tools_ship::GitShipTool;
pub use tools_start::GitStartTaskTool;

// -----------------------------------------------------------------------
// Public types
// -----------------------------------------------------------------------

/// Metadata recorded for each commit surfaced by `git_push`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitInfo {
    pub sha: String,
    pub message: String,
}

/// Per-attempt timeout and attempt budget for `git push`.
///
/// Push is a network operation and benefits from a different budget
/// than the rest of the git tools. Keeping push on its own knob also
/// makes it safe to retry: a single slow remote shouldn't force us to
/// raise every other tool's ceiling.
#[derive(Debug, Clone, Copy)]
pub struct PushPolicy {
    /// Per-attempt timeout passed to the underlying `git push`
    /// subprocess.
    pub per_attempt_timeout: Duration,
    /// Total number of attempts, including the initial one. Values
    /// below 1 are coerced to 1 at the call-site.
    pub attempts: u32,
}

impl PushPolicy {
    /// Single-attempt policy with `timeout` — preserves the pre-retry
    /// behavior for callers that don't care about the retry surface
    /// (tests, ad-hoc tools).
    pub const fn single(timeout: Duration) -> Self {
        Self {
            per_attempt_timeout: timeout,
            attempts: 1,
        }
    }

    /// Build a push policy from the crate's `ToolConfig` knobs
    /// (`git_push_timeout_ms` + `git_push_attempts`). Any `attempts`
    /// value below 1 is coerced to 1 so the call-site is free to
    /// trust the `attempts` field non-zero.
    pub fn from_config(config: &crate::ToolConfig) -> Self {
        Self {
            per_attempt_timeout: Duration::from_millis(config.git_push_timeout_ms),
            attempts: config.git_push_attempts.max(1),
        }
    }
}

/// What a push updates on `origin`.
#[derive(Debug, Clone, Copy, Default)]
pub struct PushTarget<'a> {
    /// Branch to update; `None` pushes to the current branch's name.
    pub branch: Option<&'a str>,
    /// Overwrite the remote branch even when it isn't an ancestor.
    pub force: bool,
    /// The only branch this workspace may update (a cloud machine's own
    /// branch); `None` allows any.
    pub only_branch: Option<&'a str>,
}

/// A push that landed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pushed {
    /// `origin`'s URL, user-info masked.
    pub remote: String,
    /// The branch it updated.
    pub branch: String,
    /// The commit the branch points at after the push.
    pub head: String,
    /// Commits `origin` didn't have as far as this repository knew
    /// (best-effort, at most 50).
    pub commits: Vec<CommitInfo>,
}

impl Pushed {
    /// The merge queue's marker for this push. Its `remote` is the
    /// remote's name (`origin`), not the masked URL: the queue fetches
    /// from and lands through it with git.
    #[must_use]
    pub fn marker(&self) -> QueuedPush {
        QueuedPush {
            branch: self.branch.clone(),
            head: self.head.clone(),
            remote: Some(push::REMOTE.to_string()),
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "pushed": true,
            "remote": self.remote,
            "branch": self.branch,
            "commits": self
                .commits
                .iter()
                .map(|c| serde_json::json!({"sha": c.sha, "message": c.message}))
                .collect::<Vec<_>>(),
            MERGE_QUEUE_KEY: self.marker().to_json(),
            // The hub observes the marker after the tool returns. Only
            // admission by the queue can supply a queue entry ID.
            "queued": null,
            "queue_status": "unconfirmed",
        })
    }
}

/// Branches no push may update: whichever of them is the merge queue's
/// target only moves when the queue lands an entry on it.
pub const PROTECTED_BRANCHES: &[&str] = &["main", "master"];

/// Refuse `branch` when it is one of [`PROTECTED_BRANCHES`].
pub(crate) fn check_not_protected(branch: &str) -> Result<(), GitToolError> {
    if PROTECTED_BRANCHES.contains(&branch) {
        return Err(GitToolError::ProtectedBranch {
            branch: branch.to_string(),
        });
    }
    Ok(())
}

/// Refuse `branch` when it is the merge queue's target for the repo of
/// `workspace` ([`aura_exec_merge_queue::resolve_target`]: the project's
/// setting, the committed config or origin's default branch), or the
/// target the workspace's own `.aura/merge-queue.toml` names: like the [`PROTECTED_BRANCHES`], it only changes through the
/// queue. Refusing both can only refuse more, never let a push through.
pub(crate) async fn check_not_queue_target(
    workspace: &std::path::Path,
    branch: &str,
) -> Result<(), GitToolError> {
    let resolved = aura_exec_merge_queue::resolve_target(workspace).await;
    let path = workspace.join(aura_exec_merge_queue::CONFIG_PATH);
    // No config (or an unreadable one) in the workspace names no other
    // target.
    let working = tokio::fs::read_to_string(&path)
        .await
        .ok()
        .and_then(|text| aura_exec_merge_queue::target_in(&text));
    if resolved == branch || working.as_deref() == Some(branch) {
        return Err(GitToolError::ProtectedBranch {
            branch: branch.to_string(),
        });
    }
    Ok(())
}

/// Outcome of [`git_commit_push_impl`].
///
/// The commit half and the push half are reported independently so a
/// push-only failure does not mask a successful commit. Callers
/// preserve the commit SHA in the task history instead of pretending
/// the work never happened when only the push half fails.
#[derive(Debug)]
pub struct CommitPushOutcome {
    /// Commit SHA from the local `git commit`, or `None` when there
    /// were no staged changes (i.e. the tool was a no-op).
    pub commit_sha: Option<String>,
    /// Result of the subsequent `git push`. `Ok` on success, `Err`
    /// on any push-specific failure (timeout, non-zero exit, spawn
    /// error). Independent of `commit_sha` — the commit SHA stays
    /// populated even when the push fails.
    pub push_result: Result<Pushed, GitToolError>,
}

mod names;
pub use names::{GIT_LOCAL_TOOL_NAMES, GIT_REMOTE_TOOL_NAMES, GIT_TOOL_NAMES};
