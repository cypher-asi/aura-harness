//! `git_commit_push_impl` — the transactional `add -A`+`commit`+`push`
//! group the dev-loop relies on.
//!
//! Reports commit and push outcomes independently so a push-only
//! failure does not mask a successful commit. Callers see the split
//! outcome and can decide whether the commit-landed-but-push-failed
//! state warrants a follow-up.

use std::time::Duration;

use tracing::instrument;

use super::commit::git_commit_credited;
use super::push::git_push_impl;
use super::{CommitPushOutcome, GitToolError, PushPolicy, PushTarget};

/// Combined `add -A` + `commit` + `push` — the transactional group the
/// dev-loop relies on.
///
/// Commit failures propagate via the outer `Result` (nothing landed).
/// Push failures are reported inline via [`CommitPushOutcome::push_result`]
/// so the caller still sees the commit SHA — the task's work is locally
/// persisted even if the remote wasn't reachable.
#[instrument(skip_all, fields(op = "commit_and_push"))]
pub async fn git_commit_push_impl(
    workspace: &std::path::Path,
    message: &str,
    target: PushTarget<'_>,
    commit_timeout: Duration,
    push_policy: PushPolicy,
    credit: Option<&aura_core_types::commit_credit::CommitCredit>,
) -> Result<CommitPushOutcome, GitToolError> {
    let commit_sha = git_commit_credited(workspace, message, credit, commit_timeout).await?;
    let push_result = git_push_impl(workspace, target, push_policy).await;
    Ok(CommitPushOutcome {
        commit_sha,
        push_result,
    })
}
