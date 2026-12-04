//! A runner as merge leader of a repo with lanes ([`crate::lanes`]): its
//! queue lands lanes' tips on the target, its lanes' queues run beside it,
//! and every push it takes in goes to a lane. Its page shows every
//! queue's entries and runs, as one queue.

use super::{QueueRunner, RunnerSpec, PAGE_RUNS};
use crate::config::GIT_TIMEOUT;
use crate::entry::{MergeEntry, MergeRequest};
use crate::error::QueueError;
use crate::lanes::{LaneHost, LaneHostSpec, Topology};
use crate::lease::LeaseTimes;
use crate::processor::MergeQueue;
use crate::runs::RunRecord;
use crate::state::Enqueued;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How often the leader queues its lanes' tips on their parents.
pub const LANE_FEED_EVERY: Duration = Duration::from_secs(15);

/// The lanes `target`'s lanes file names, hosted beside `leader` and
/// running until `cancel`; `None` without lanes. A file refused, or lanes
/// that can't be opened, are logged and the runner runs without lanes.
pub(super) async fn open_lanes(
    spec: &RunnerSpec,
    leader: &MergeQueue,
    target: &str,
    times: LeaseTimes,
    cancel: &CancellationToken,
) -> Option<Arc<LaneHost>> {
    let top = leader.repo().top.clone();
    let topology = match Topology::read(&top, &spec.remote, target, GIT_TIMEOUT).await {
        Ok(Some(topology)) => topology,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, "The merge lanes were refused; the leader tests every push");
            return None;
        }
    };
    let host_spec = LaneHostSpec {
        top,
        work: spec.work.clone(),
        remote: spec.remote.clone(),
        owner: spec.owner.clone(),
        target: target.to_string(),
        times,
    };
    match LaneHost::open(host_spec, topology, leader.clone()).await {
        Ok(host) => {
            let host = Arc::new(host);
            host.start(cancel, LANE_FEED_EVERY);
            let lanes = host.topology().lanes().len();
            tracing::info!(lanes, "The merge leader runs its lanes");
            Some(host)
        }
        Err(error) => {
            tracing::warn!(%error, "Could not open the merge lanes; the leader tests every push");
            None
        }
    }
}

impl QueueRunner {
    /// Its lanes, when it leads some.
    #[must_use]
    pub fn lanes(&self) -> Option<&Arc<LaneHost>> {
        self.lanes.as_ref()
    }

    /// Queue `request`, a push: on its lane when the runner leads lanes,
    /// else on its own queue.
    pub(super) async fn admit(&self, request: MergeRequest) -> Result<Enqueued, QueueError> {
        match &self.lanes {
            Some(lanes) => Ok(lanes.route(request).await?.1),
            None => self.queue.enqueue(request).await,
        }
    }

    /// The queue holding entry `id`: a lane's, else its own.
    pub(super) async fn queue_for(&self, id: Option<&crate::EntryId>) -> MergeQueue {
        let (Some(lanes), Some(id)) = (&self.lanes, id) else {
            return self.queue.clone();
        };
        match lanes.queue_holding(id).await {
            Some(queue) => queue,
            None => self.queue.clone(),
        }
    }

    /// Its queue's live entries and newest `finished` finished ones, its
    /// lanes' beside them, oldest first; and how many finished are older.
    pub(super) async fn every_entry(&self, finished: usize) -> (crate::QueuePage, Vec<MergeEntry>) {
        let page = self.queue.page(finished).await;
        let Some(lanes) = &self.lanes else {
            return (page, Vec::new());
        };
        let (on_lanes, _) = lanes.lane_entries(finished).await;
        (page, on_lanes)
    }

    /// Its newest runs and its lanes', newest first.
    pub(super) async fn every_run(&self, owner: &str) -> Vec<RunRecord> {
        let mut runs = self.queue.runs_by(PAGE_RUNS, owner).await;
        let Some(lanes) = &self.lanes else {
            return runs;
        };
        for lane in lanes.topology().lanes() {
            if let Some(queue) = lanes.lane_queue(&lane.name) {
                let by = format!("{owner} lane {}", lane.name);
                runs.extend(queue.runs_by(PAGE_RUNS, &by).await);
            }
        }
        runs.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        runs.truncate(PAGE_RUNS);
        runs
    }

    /// Wait for its lanes' queues to stop, at most `wait`.
    pub(super) async fn lanes_stopped(&self, wait: Duration) {
        let Some(lanes) = &self.lanes else {
            return;
        };
        if tokio::time::timeout(wait, lanes.stopped()).await.is_err() {
            tracing::warn!("The merge lanes didn't stop when asked");
        }
    }
}
