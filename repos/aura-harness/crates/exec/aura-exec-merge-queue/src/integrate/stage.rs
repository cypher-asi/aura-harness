//! Approving a tested merge on GitHub before it lands through a forge.
//!
//! A target whose ruleset requires the queue's status
//! ([`crate::forge::STATUS_CONTEXT`]) takes a push only of a commit that
//! carries it, and GitHub takes a status only on a commit it has. The
//! queue's merge exists only in its own clone until it lands, so when the
//! target requires the status ([`OwnStatus::Required`]), or its required
//! checks couldn't be read ([`OwnStatus::Unknown`]):
//!
//! 1. The tested merge is pushed to the queue's staging branch
//!    `aura-merge-queue/<target>` ([`staging_branch`]), forced: the branch
//!    is the queue's own and holds only the last tested merge.
//! 2. The success statuses are set, the one on the commit the target
//!    moves to last. When the target requires it, that one must be set,
//!    or nothing is pushed (GitHub would refuse it) and the queue holds,
//!    naming the token's Commit statuses permission as the likely cause;
//!    after a failed read it is set as well as it can be.
//! 3. The target is pushed as ever ([`GitIntegrator::land`]).
//!
//! The staging branch is left after the landing: the next one
//! force-updates it, and deleting it would cost a push per landing. A
//! target that doesn't require the status lands as before: no staging
//! push, every status set as well as it can be.
//!
//! A staging push that fails stops the entry as a failed landing push
//! does ([`push_failed`]): a refused login or the network's trouble holds
//! the queue, anything else fails the entry.

use super::access::{push_failed, LOGIN_EXPIRED};
use super::pull_request::status;
use super::revision_checks::OwnStatus;
use super::{GitIntegrator, Step, Stop};
use crate::entry::{short_sha, MergeEntry};
use crate::forge::{CheckState, Forge, ForgeError, STATUS_CONTEXT};

/// The prefix of the queue's staging branch: `aura-merge-queue/<target>`.
const STAGING_PREFIX: &str = "aura-merge-queue";

/// The branch the queue stages its tested merges for `target` on.
pub(super) fn staging_branch(target: &str) -> String {
    format!("{STAGING_PREFIX}/{target}")
}

/// A tested commit about to land through a forge.
pub(super) struct Approval<'a> {
    /// The entry it lands for: the remote it is staged on
    pub(super) entry: &'a MergeEntry,
    /// Whether the target requires the queue's status
    pub(super) own: OwnStatus,
    /// The commit the target moves to
    pub(super) tip: &'a str,
    /// What its status says
    pub(super) text: &'a str,
}

impl GitIntegrator {
    /// Mark `passed` (the PRs' heads, a batch's links under the tip) and
    /// then the tip of `approval` passed, staging the tip on GitHub first
    /// when the target requires the status. Only the tip's status, when
    /// required, stops the landing if it can't be set.
    pub(super) async fn approve(
        &self,
        forge: &dyn Forge,
        approval: &Approval<'_>,
        passed: &[&str],
    ) -> Step<()> {
        let (tip, text) = (approval.tip, approval.text);
        if approval.own != OwnStatus::BestEffort {
            self.stage(approval.entry, tip).await?;
        }
        for sha in passed {
            status(forge, sha, CheckState::Success, text).await;
        }
        match approval.own {
            OwnStatus::BestEffort | OwnStatus::Unknown => {
                status(forge, tip, CheckState::Success, text).await;
            }
            OwnStatus::Required => forge
                .set_status(tip, CheckState::Success, text)
                .await
                .map_err(|error| self.status_refused(tip, &error))?,
        }
        Ok(())
    }

    /// Push `landing` to the staging branch on `entry`'s remote, so
    /// GitHub has it to set its status on. Nothing to do for a local
    /// target.
    async fn stage(&self, entry: &MergeEntry, landing: &str) -> Step<()> {
        let Some(remote) = entry.remote.as_deref() else {
            return Ok(());
        };
        let staging = staging_branch(&self.config.target);
        self.feed.wait_on(format!(
            "the push of the tested merge to {staging} on {remote}"
        ));
        let what = format!("could not stage the tested merge on {staging} for its status");
        let spec = format!("+{landing}:refs/heads/{staging}");
        let pushed = self
            .checked_push(remote, &["push", "--porcelain", remote, &spec])
            .await;
        match pushed {
            Ok(out) if out.ok => {
                tracing::info!(entry = %entry.id, %staging, landing = %short_sha(landing), "Staged the tested merge for its status");
                Ok(())
            }
            Ok(out) => {
                tracing::warn!(entry = %entry.id, %staging, stderr = %out.stderr, "Could not stage the tested merge");
                Err(push_failed(&what, &out.stderr))
            }
            Err(error) => {
                tracing::warn!(entry = %entry.id, %staging, %error, "Could not stage the tested merge");
                Err(prefixed(&what, Stop::from(error)))
            }
        }
    }

    /// The hold when the required status on `tip` couldn't be set: the
    /// push would be refused, so nothing lands.
    fn status_refused(&self, tip: &str, error: &ForgeError) -> Stop {
        let target = &self.config.target;
        tracing::warn!(%error, sha = %short_sha(tip), "Could not post the merge queue's required status; landing nothing");
        Stop::Hold(Box::new(super::trouble::forge_hold(format!(
            "the merge queue's status {STATUS_CONTEXT}, which {target} requires, could not be \
             posted on the tested merge {}, so nothing landed (GitHub would refuse the push): \
             the queue's GitHub token likely lacks the Commit statuses (write) permission; {error}",
            short_sha(tip)
        ))))
    }
}

/// `stop` with `what` put before its reason; a login hold keeps the
/// reason the Queue tab knows it by ([`LOGIN_EXPIRED`]).
fn prefixed(what: &str, stop: Stop) -> Stop {
    match stop {
        Stop::Fail(mut failure) => {
            failure.reason = format!("{what}: {}", failure.reason);
            Stop::Fail(failure)
        }
        Stop::Hold(mut hold) if hold.reason != LOGIN_EXPIRED => {
            hold.reason = format!("{what}: {}", hold.reason);
            Stop::Hold(hold)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{FailureKind, HoldKind};

    #[test]
    fn the_staging_branch_is_the_queues_own_per_target() {
        assert_eq!(staging_branch("main"), "aura-merge-queue/main");
        assert_eq!(staging_branch("aura/next"), "aura-merge-queue/aura/next");
    }

    #[test]
    fn a_failed_stage_says_what_failed_but_a_login_hold_keeps_its_reason() {
        let what = "could not stage the tested merge on aura-merge-queue/main for its status";
        let failed = prefixed(what, Stop::fail(FailureKind::Other, "boom"));
        assert!(matches!(failed, Stop::Fail(f) if f.reason == format!("{what}: boom")));
        let login = super::super::access::login_hold("fatal: Authentication failed");
        let held = prefixed(what, Stop::Hold(Box::new(login)));
        assert!(matches!(held, Stop::Hold(h) if h.reason == LOGIN_EXPIRED));
        let network = super::super::trouble::forge_hold("the remote end hung up".into());
        let held = prefixed(what, Stop::Hold(Box::new(network)));
        assert!(matches!(
            held,
            Stop::Hold(h) if h.kind == HoldKind::ForgeUnavailable && h.reason.starts_with(what)
        ));
    }
}
