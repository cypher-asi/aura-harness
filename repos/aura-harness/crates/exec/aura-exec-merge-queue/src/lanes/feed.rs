//! Each lane's tip into its parent's queue, every pass of
//! [`LaneHost::feed_once`]:
//!
//! - A lane whose tip is on its parent has nothing to land. When its
//!   parent moved past it and nothing runs on it, it is fast-forwarded to
//!   the parent's tip, so its next entries are tested on what they will
//!   land on.
//! - A lane with commits its parent lacks has its tip queued on the
//!   parent as one entry (a newer tip takes the waiting entry's place).
//! - A lane whose tip failed on its parent is rebuilt: drained, its
//!   entries not on the parent given back to its queue, and its branch
//!   forced to the parent's tip. Its queue then tests them again on the
//!   parent's tip, and its batches' bisection finds the entry at fault,
//!   whose agent hears why as from any failed landing.
//!
//! ## Invariants
//!
//! - A lane is forced only while drained, from the tip that failed, fenced
//!   on its lease ([`crate::lease::RemoteLease::push_fenced_over`]); a lane
//!   that moved meanwhile is left as it is, for the next pass.
//! - Entries go back before the branch is forced: a pass cut off between
//!   the two leaves them queued on a lane that still has them, where they
//!   land again as already merged.

use super::host::{HostedLane, LaneHost};
use crate::config::GIT_TIMEOUT;
use crate::entry::{EntryId, MergeRequest, MergeStatus, Origin, QueuedPush};
use crate::error::QueueError;
use crate::git;
use crate::lease::Fenced;
use crate::state::Enqueued;
use std::collections::HashMap;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long a lane to be rebuilt starts nothing, renewed each pass.
const REBUILD_DRAIN: Duration = Duration::from_secs(30 * 60);
/// Where each lane's and the target's tip is fetched to: `<SEEN>/<branch>`.
pub(super) const SEEN: &str = "refs/aura-queue/lanes-seen";

/// What one pass did.
#[derive(Debug, Default)]
pub struct FeedReport {
    /// The lanes whose tips were queued on their parents, and how
    pub fed: Vec<(String, Enqueued)>,
    /// The lanes fast-forwarded to their parents
    pub synced: Vec<String>,
    /// The lanes rebuilt, and the entries each gave back
    pub rebuilt: Vec<(String, Vec<EntryId>)>,
}

impl LaneHost {
    /// One pass over every lane.
    ///
    /// # Errors
    /// The remote couldn't be read, or a queue saved.
    pub async fn feed_once(&self) -> Result<FeedReport, QueueError> {
        let tips = self.tips().await?;
        let mut report = FeedReport::default();
        for lane in &self.lanes {
            let (Some(tip), Some(parent)) = (tips.get(&lane.branch), tips.get(&lane.parent)) else {
                continue;
            };
            self.feed_lane(lane, tip, parent, &mut report).await?;
        }
        Ok(report)
    }

    /// [`Self::feed_once`] every `every` until `cancel`.
    pub(super) async fn feed_every(&self, every: Duration, cancel: CancellationToken) {
        loop {
            match self.feed_once().await {
                Ok(report) => log(&report),
                Err(error) => tracing::debug!(%error, "Could not feed the merge lanes"),
            }
            tokio::select! {
                () = cancel.cancelled() => return,
                () = tokio::time::sleep(every) => {}
            }
        }
    }

    async fn feed_lane(
        &self,
        lane: &HostedLane,
        tip: &str,
        parent: &str,
        report: &mut FeedReport,
    ) -> Result<(), QueueError> {
        let name = lane.lane.name.clone();
        if tip == parent || self.is_ancestor(tip, parent).await? {
            self.end_rebuild(lane);
            if tip != parent && self.idle(lane).await && self.sync(lane, parent).await? {
                report.synced.push(name);
            }
            return Ok(());
        }
        let Some(onto) = self.queue_onto(&lane.parent) else {
            return Ok(());
        };
        let entries = onto.entries().await;
        let at_tip = entries
            .iter()
            .rev()
            .find(|entry| entry.branch == lane.branch && entry.head == tip);
        match at_tip {
            Some(entry) if entry.is_open_failure() => {
                if let Some(back) = self.rebuild(lane, tip, parent).await? {
                    report.rebuilt.push((name, back));
                }
            }
            Some(_) => self.end_rebuild(lane),
            None => {
                self.end_rebuild(lane);
                let enqueued = self.number(onto, self.tip_request(lane, tip)).await?;
                report.fed.push((name, enqueued));
            }
        }
        Ok(())
    }

    /// The entry of `lane`'s tip on its parent.
    fn tip_request(&self, lane: &HostedLane, tip: &str) -> MergeRequest {
        MergeRequest {
            push: QueuedPush {
                branch: lane.branch.clone(),
                head: tip.to_string(),
                remote: Some(self.spec.remote.clone()),
            },
            origin: Origin {
                agent_name: Some(format!("lane {}", lane.lane.name)),
                ..Origin::default()
            },
        }
    }

    /// Fast-forward `lane` to `parent`, its parent's tip; whether it moved.
    async fn sync(&self, lane: &HostedLane, parent: &str) -> Result<bool, QueueError> {
        let branch = format!("refs/heads/{}", lane.branch);
        let fenced = lane.lease.push_fenced(parent, &branch).await?;
        Ok(fenced == Fenced::Pushed)
    }

    /// Rebuild `lane`, whose `tip` failed on its parent at `parent`, once
    /// it is drained; the entries it gave back, `None` until it is done.
    async fn rebuild(
        &self,
        lane: &HostedLane,
        tip: &str,
        parent: &str,
    ) -> Result<Option<Vec<EntryId>>, QueueError> {
        lock(&self.rebuilding).insert(lane.lane.name.clone());
        if !lane.queue.drain_for(REBUILD_DRAIN) {
            return Ok(None);
        }
        let ids = self.unlanded(lane, tip, parent).await?;
        let why = format!(
            "lane {}'s tip {} failed on {}; the lane was rebuilt on {} and lands this again",
            lane.lane.name,
            crate::short_sha(tip),
            lane.parent,
            crate::short_sha(parent),
        );
        let back = lane.queue.reopen(ids, &why).await?;
        let branch = format!("refs/heads/{}", lane.branch);
        if lane.lease.push_fenced_over(parent, &branch, tip).await? != Fenced::Pushed {
            return Ok(None);
        }
        tracing::info!(lane = %lane.lane.name, back = back.len(), "Rebuilt a merge lane on its parent");
        self.end_rebuild(lane);
        Ok(Some(back))
    }

    /// The entries merged on `lane` that are in its `tip` but not on its
    /// parent at `parent`.
    async fn unlanded(
        &self,
        lane: &HostedLane,
        tip: &str,
        parent: &str,
    ) -> Result<Vec<EntryId>, QueueError> {
        let mut ids = Vec::new();
        for entry in lane.queue.entries().await {
            if entry.status != MergeStatus::Merged {
                continue;
            }
            if self.is_ancestor(&entry.head, tip).await?
                && !self.is_ancestor(&entry.head, parent).await?
            {
                ids.push(entry.id);
            }
        }
        Ok(ids)
    }

    /// End `lane`'s drain for a rebuild, if it drains for one.
    fn end_rebuild(&self, lane: &HostedLane) {
        if lock(&self.rebuilding).remove(&lane.lane.name) {
            lane.queue.drain_for(Duration::ZERO);
        }
    }

    /// Whether nothing runs on `lane`.
    async fn idle(&self, lane: &HostedLane) -> bool {
        lane.queue
            .entries()
            .await
            .iter()
            .all(|entry| entry.status != MergeStatus::Running)
    }

    /// The tips of the target and every lane on the remote, fetched.
    pub(super) async fn tips(&self) -> Result<HashMap<String, String>, QueueError> {
        let (top, remote) = (&self.spec.top, &self.spec.remote);
        let target = format!("refs/heads/{}", self.spec.target);
        let lanes = format!("refs/heads/{}*", super::LANE_PREFIX);
        let listed = git::ok(top, &["ls-remote", remote, &target, &lanes], GIT_TIMEOUT).await?;
        let tips: HashMap<String, String> = listed
            .lines()
            .filter_map(|line| {
                let (sha, name) = line.split_once('\t')?;
                let branch = name.strip_prefix("refs/heads/")?;
                Some((branch.to_string(), sha.to_string()))
            })
            .collect();
        let specs: Vec<String> = tips
            .keys()
            .map(|branch| format!("+refs/heads/{branch}:{SEEN}/{branch}"))
            .collect();
        if !specs.is_empty() {
            let mut args: Vec<&str> = git::FETCH_ARGS.to_vec();
            args.push(remote);
            args.extend(specs.iter().map(String::as_str));
            git::ok(top, &args, GIT_TIMEOUT).await?;
        }
        Ok(tips)
    }

    async fn is_ancestor(&self, ancestor: &str, of: &str) -> Result<bool, QueueError> {
        let args = ["merge-base", "--is-ancestor", ancestor, of];
        Ok(git::run(&self.spec.top, &args, GIT_TIMEOUT).await?.ok)
    }
}

fn log(report: &FeedReport) {
    for (lane, enqueued) in &report.fed {
        tracing::info!(%lane, id = %enqueued.id(), "Queued a merge lane's tip on its parent");
    }
    for lane in &report.synced {
        tracing::info!(%lane, "Brought a merge lane up to its parent");
    }
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
