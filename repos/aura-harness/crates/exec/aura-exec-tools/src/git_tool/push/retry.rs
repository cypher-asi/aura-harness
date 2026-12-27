//! One `git push`, retried: the loop and what each failed attempt
//! means. Shared by an agent's own push ([`super::git_push_impl`]) and
//! the hub publishing a cloud machine's branch
//! ([`crate::git_tool::relay`]).

use std::path::Path;
use std::time::Duration;

use tracing::warn;

use super::{
    duration_millis_u64, push_backoff_for_attempt, stderr_looks_remote_exhausted,
    stderr_looks_transient, stderr_looks_unauthorized, workflow,
};
use crate::git_tool::executor::network;
use crate::git_tool::{GitToolError, PushPolicy};

/// A `git push` run until it lands or fails for good.
pub(in crate::git_tool) struct RetriedPush<'a> {
    /// `origin`'s URL, user-info masked, for logs and errors.
    pub(in crate::git_tool) remote: &'a str,
    /// The branch the push updates.
    pub(in crate::git_tool) branch: &'a str,
    /// Timeout of each attempt, and how many there are.
    pub(in crate::git_tool) policy: PushPolicy,
    /// The branch is a cloud machine's (a refusal is worded for one).
    pub(in crate::git_tool) cloud: bool,
}

impl RetriedPush<'_> {
    /// Run `git push <args>` in `workspace`, again after each transient
    /// failure while attempts are left. Returns the attempt that landed,
    /// counted from 1.
    pub(in crate::git_tool) async fn run(
        &self,
        workspace: &Path,
        args: &[&str],
        grant: Option<&crate::git_tool::relay::GithubGrant>,
    ) -> Result<u32, GitToolError> {
        let timeout = self.policy.per_attempt_timeout;
        let attempts = self.policy.attempts.max(1);
        let mut last_err: Option<GitToolError> = None;
        for attempt in 0..attempts {
            let Err(err) = network(workspace, "push", args, timeout, grant).await else {
                return Ok(attempt + 1);
            };
            let failed = FailedAttempt {
                remote: self.remote,
                branch: self.branch,
                attempt,
                attempts,
                cloud: self.cloud,
            };
            match failed.next_step(err) {
                NextStep::GiveUp(err) => {
                    last_err = Some(err);
                    break;
                }
                NextStep::Retry { err, backoff } => {
                    last_err = Some(err);
                    tokio::time::sleep(backoff).await;
                }
            }
        }
        // The loop always records an error before it ends: `attempts` is
        // at least 1. The fallback only keeps this total.
        Err(last_err.unwrap_or(GitToolError::Timeout("push", timeout)))
    }
}

/// What the retry loop does after a failed attempt.
pub(super) enum NextStep {
    /// Stop; this error is the push's result.
    GiveUp(GitToolError),
    /// Wait `backoff`, then try again.
    Retry {
        err: GitToolError,
        backoff: Duration,
    },
}

/// One failed push attempt, with what the classifiers and log lines
/// need to know about it.
pub(super) struct FailedAttempt<'a> {
    pub(super) remote: &'a str,
    pub(super) branch: &'a str,
    /// Zero-based index of this attempt.
    pub(super) attempt: u32,
    pub(super) attempts: u32,
    /// Pushed from a cloud machine (the branch is pinned).
    pub(super) cloud: bool,
}

impl FailedAttempt<'_> {
    /// Classify `err` and log the decision.
    pub(super) fn next_step(&self, err: GitToolError) -> NextStep {
        if let Some(permanent) = self.permanent_failure(&err) {
            return NextStep::GiveUp(permanent);
        }
        let Self {
            remote,
            branch,
            attempt,
            attempts,
            ..
        } = *self;
        let transient = match &err {
            GitToolError::Timeout(_, _) => true,
            GitToolError::NonZeroExit { stderr, .. } => stderr_looks_transient(stderr),
            // Spawn / arg errors never retry — they are
            // deterministic misconfigurations.
            _ => false,
        };
        let attempts_left = attempts - (attempt + 1);
        if !transient || attempts_left == 0 {
            if transient {
                warn!(
                    %remote,
                    %branch,
                    attempt = attempt + 1,
                    error = %err,
                    "git push failed after exhausting retry budget"
                );
            } else {
                warn!(
                    %remote,
                    %branch,
                    attempt = attempt + 1,
                    error = %err,
                    "git push failed (non-retryable)"
                );
            }
            return NextStep::GiveUp(err);
        }
        let backoff = push_backoff_for_attempt(attempt);
        warn!(
            %remote,
            %branch,
            attempt = attempt + 1,
            attempts_left,
            backoff_ms = duration_millis_u64(backoff),
            error = %err,
            "git push failed transiently; retrying"
        );
        NextStep::Retry { err, backoff }
    }

    /// The dedicated error for a failure no retry can fix (remote
    /// storage exhausted, credentials refused), or `None`.
    fn permanent_failure(&self, err: &GitToolError) -> Option<GitToolError> {
        let GitToolError::NonZeroExit { stderr, .. } = err else {
            return None;
        };
        let Self {
            remote,
            branch,
            attempt,
            ..
        } = *self;
        // Remote storage exhaustion: short-circuit with a dedicated
        // variant so the dev-loop renders an actionable recovery hint.
        // Retrying cannot heal remote disk within our backoff window.
        if stderr_looks_remote_exhausted(stderr) {
            warn!(
                %remote,
                %branch,
                attempt = attempt + 1,
                error = %err,
                "git push failed: remote storage exhausted; not retrying"
            );
            return Some(GitToolError::RemoteStorageExhausted {
                op: "push",
                stderr: stderr.clone(),
            });
        }
        if let Some(hint) = workflow::workflow_rejection_hint(stderr) {
            warn!(%remote, %branch, "GitHub rejected workflow update; not retrying");
            return Some(GitToolError::WorkflowRejected(hint));
        }
        if stderr_looks_unauthorized(stderr) {
            warn!(
                %remote,
                %branch,
                attempt = attempt + 1,
                error = %err,
                "git push failed: credentials refused; not retrying"
            );
            return Some(GitToolError::Unauthorized {
                remote: remote.to_string(),
                cloud: self.cloud,
                stderr: stderr.clone(),
            });
        }
        None
    }
}
