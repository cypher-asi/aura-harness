//! The agent's own head on a branch, never a merge the queue made.
//!
//! The queue no longer writes to agents' branches (roadmap item 5), but a
//! queue from before that pushed its tested merge onto the PR's branch,
//! and a run tried again then merged that merge again: q874 landed as
//! three nested merges, q876, q12 and q883 as two. A branch whose tip is
//! such a commit is unwrapped here to the agent's own head beneath it,
//! which is what is tested and landed; the PR, whose head then never
//! reaches the target, is closed with a comment once the head landed.
//!
//! ## Invariants
//!
//! - The queue never merges a commit it made itself (its committer is the
//!   queue, [`git::made_by_queue`]): it follows such a tip's second
//!   parents, at most [`MAX_UNWRAP`] of them, to the first commit it
//!   didn't make, or fails the entry.
//! - Nothing is pushed to the branch: the queue's merge left on it goes
//!   with the branch, deleted only while it is still at that tip.

use super::{GitIntegrator, Step, Stop, ENTRY_REF};
use crate::entry::{short_sha, MergeEntry};
use crate::forge::Forge;
use crate::git;
use crate::report::FailureKind;

/// Most queue merges a branch tip is unwrapped through (q874 nested 3).
const MAX_UNWRAP: usize = 8;

/// A branch's heads, as fetched.
pub(super) struct BranchHeads {
    /// The branch's tip: the PR's head, and what its deletion is leased on
    pub tip: String,
    /// The agent's own head: the tip, unless the queue made the tip; then
    /// the first commit down its second parents the queue didn't make.
    /// What is tested and landed.
    pub agent: String,
}

impl BranchHeads {
    /// Whether the tip is a merge the queue made around the agent's head.
    pub(super) fn wrapped(&self) -> bool {
        self.tip != self.agent
    }
}

impl GitIntegrator {
    /// The branch's heads as fetched. The tip must still hold the queued
    /// commit, and the agent's head under it must hold it too, unless the
    /// queued commit is itself a merge the queue made.
    pub(super) async fn branch_heads(&self, entry: &MergeEntry) -> Step<BranchHeads> {
        let top = &self.repo.top;
        let timeout = self.config.git_timeout;
        let tip = git::run(
            top,
            &["rev-parse", "--verify", "--quiet", ENTRY_REF],
            timeout,
        )
        .await?;
        if !tip.ok {
            return Err(Stop::fail(
                FailureKind::Other,
                format!("branch {} is gone from the remote", entry.branch),
            ));
        }
        let tip = tip.stdout;
        if !self.is_ancestor(&entry.head, &tip).await? {
            return Err(Stop::fail(
                FailureKind::Other,
                format!(
                    "{} no longer holds the queued commit {} (was it force-pushed?); ship again",
                    entry.branch,
                    entry.short_head()
                ),
            ));
        }
        let agent = self.unwrapped(entry, &tip).await?;
        let held = agent == tip
            || self.is_ancestor(&entry.head, &agent).await?
            || self.made_by_queue(&entry.head).await;
        if !held {
            return Err(Stop::fail(
                FailureKind::Other,
                format!(
                    "{}'s tip {} is a merge the merge queue made, and the agent's own head under \
                     it doesn't hold the queued commit {}; ship again",
                    entry.branch,
                    short_sha(&tip),
                    entry.short_head()
                ),
            ));
        }
        Ok(BranchHeads { tip, agent })
    }

    /// `tip`, or, when the queue made it, the first commit down its
    /// second parents that the queue didn't make.
    async fn unwrapped(&self, entry: &MergeEntry, tip: &str) -> Step<String> {
        let mut at = tip.to_string();
        for _ in 0..=MAX_UNWRAP {
            if !self.made_by_queue(&at).await {
                if at != tip {
                    tracing::warn!(
                        branch = %entry.branch,
                        tip = %short_sha(tip),
                        agent = %short_sha(&at),
                        "The branch's tip is a merge the queue made; landing the agent's own head"
                    );
                }
                return Ok(at);
            }
            let second = format!("{at}^2");
            let parent = git::run(
                &self.repo.top,
                &["rev-parse", "--verify", "--quiet", &second],
                self.config.git_timeout,
            )
            .await?;
            if !parent.ok {
                break;
            }
            at = parent.stdout;
        }
        Err(Stop::fail(
            FailureKind::Other,
            format!(
                "{}'s tip {} is a commit the merge queue made, and the agent's own head under \
                 it can't be told; ship again",
                entry.branch,
                short_sha(tip)
            ),
        ))
    }

    /// Whether the queue made `sha` ([`git::made_by_queue`]).
    pub(super) async fn made_by_queue(&self, sha: &str) -> bool {
        git::made_by_queue(&self.repo.top, sha, self.config.git_timeout).await
    }

    /// Whether `ancestor` is in `of`'s history.
    async fn is_ancestor(&self, ancestor: &str, of: &str) -> Step<bool> {
        let out = git::run(
            &self.repo.top,
            &["merge-base", "--is-ancestor", ancestor, of],
            self.config.git_timeout,
        )
        .await?;
        Ok(out.ok)
    }

    /// Close PR `number`, whose branch tip is the queue's merge `heads`
    /// wrapped: the agent's head landed as `landing`, but that tip never
    /// reaches the target, so GitHub won't mark the PR merged. Logged
    /// when the forge can't be told: the landing stands either way.
    pub(super) async fn close_wrapped(
        &self,
        forge: &dyn Forge,
        number: u64,
        heads: &BranchHeads,
        landing: &str,
    ) {
        let name = &self.config.target;
        let said = format!(
            "The merge queue landed this branch's own head {agent} on {name} as {landing}. \
             The branch's tip {tip} is a merge an older merge queue made and pushed here; \
             it is not merged again, so the queue closes this PR.",
            agent = short_sha(&heads.agent),
            landing = short_sha(landing),
            tip = short_sha(&heads.tip),
        );
        if let Err(error) = forge.close(number, &said).await {
            tracing::warn!(%error, pr = number, "Could not close the PR of a landed head");
        }
    }
}
