//! The merge leader running its lanes' queues beside its own, in its
//! clone: each lane a [`MergeQueue`] of its own (its file, work folder,
//! private refs and lease), targeting the lane's branch.
//!
//! ## Invariants
//!
//! - The leader alone takes pushes in and names them: [`LaneHost::route`]
//!   gives each push to one leaf lane and an id past every id of the
//!   leader's queue and its lanes', one push at a time.
//! - A branch with an entry on a lane stays on that lane: its next push
//!   merges over what the lane already has of it.
//! - The leader's own queue holds lanes' tips only, never a push.

use super::assign::pick;
use super::topology::{Lane, Topology};
use crate::config::{QueueConfig, GIT_TIMEOUT};
use crate::entry::{EntryId, MergeEntry, MergeRequest, QueuedPush};
use crate::error::QueueError;
use crate::git;
use crate::integrate::{GitIntegrator, RepoPaths};
use crate::lease::{lane_lease_ref, LeaseTimes, RemoteLease};
use crate::processor::{Limits, MergeQueue};
use crate::state::Enqueued;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Where a push is fetched to so its files can be read for routing.
const ROUTE_REF: &str = "refs/aura-queue/lanes-route";
/// Where the target is fetched to beside it.
const ROUTE_TARGET_REF: &str = "refs/aura-queue/lanes-route-target";

/// What a leader hosts its lanes with.
#[derive(Debug, Clone)]
pub struct LaneHostSpec {
    /// The clone every queue lands from
    pub top: PathBuf,
    /// The leader's work folder; each lane works in `lanes/<name>` of it
    pub work: PathBuf,
    /// The remote the target and the lanes are on
    pub remote: String,
    /// Who the leader holds the leases as
    pub owner: String,
    /// The target the top lanes land on
    pub target: String,
    /// How long each lane's lease lasts
    pub times: LeaseTimes,
}

/// One lane's queue, hosted.
pub(super) struct HostedLane {
    pub(super) lane: Lane,
    /// Its branch
    pub(super) branch: String,
    /// The branch it lands on
    pub(super) parent: String,
    pub(super) queue: MergeQueue,
    pub(super) lease: Arc<RemoteLease>,
}

/// A leader's lanes, each with its queue.
pub struct LaneHost {
    pub(super) spec: LaneHostSpec,
    topology: Topology,
    pub(super) leader: MergeQueue,
    pub(super) lanes: Vec<HostedLane>,
    /// Held while a push is named, so two never get one id
    numbering: tokio::sync::Mutex<()>,
    /// The lanes draining to be rebuilt (`feed`)
    pub(super) rebuilding: std::sync::Mutex<HashSet<String>>,
    tasks: std::sync::Mutex<Vec<JoinHandle<()>>>,
}

impl std::fmt::Debug for LaneHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaneHost")
            .field("topology", &self.topology)
            .finish_non_exhaustive()
    }
}

impl LaneHost {
    /// Open the queue of every lane `topology` names, beside `leader`, the
    /// target's queue, creating each lane's branch at the target's tip
    /// when the remote lacks it. Nothing runs until [`Self::start`].
    ///
    /// # Errors
    /// A lane's queue can't be opened, or its branch made.
    pub async fn open(
        spec: LaneHostSpec,
        topology: Topology,
        leader: MergeQueue,
    ) -> Result<Self, QueueError> {
        let mut lanes = Vec::with_capacity(topology.lanes().len());
        for lane in topology.lanes() {
            lanes.push(open_lane(&spec, &topology, lane).await?);
        }
        let host = Self {
            spec,
            topology,
            leader,
            lanes,
            numbering: tokio::sync::Mutex::new(()),
            rebuilding: std::sync::Mutex::default(),
            tasks: std::sync::Mutex::default(),
        };
        host.make_branches().await?;
        Ok(host)
    }

    /// Run every lane's queue, and feed their tips up every `every`,
    /// until `cancel`.
    pub fn start(self: &Arc<Self>, cancel: &CancellationToken, every: std::time::Duration) {
        let mut tasks = lock(&self.tasks);
        for lane in &self.lanes {
            let (queue, token) = (lane.queue.clone(), cancel.child_token());
            tasks.push(tokio::spawn(async move { queue.run(token).await }));
        }
        let (host, token) = (Arc::clone(self), cancel.child_token());
        tasks.push(tokio::spawn(
            async move { host.feed_every(every, token).await },
        ));
    }

    /// Wait for every lane's queue to stop, once its cancel was given.
    pub async fn stopped(&self) {
        let tasks = std::mem::take(&mut *lock(&self.tasks));
        for task in tasks {
            if let Err(error) = task.await {
                tracing::warn!(%error, "A merge lane's task ended badly");
            }
        }
    }

    /// Give every lane's lease up; a lease that can't be is logged, and
    /// expires on its own.
    pub async fn release(&self) {
        for lane in &self.lanes {
            if let Err(error) = lane.lease.release().await {
                tracing::warn!(%error, lane = %lane.lane.name, "Could not release a lane's lease");
            }
        }
    }

    /// The lanes.
    #[must_use]
    pub fn topology(&self) -> &Topology {
        &self.topology
    }

    /// Lane `name`'s queue.
    #[must_use]
    pub fn lane_queue(&self, name: &str) -> Option<&MergeQueue> {
        self.lane(name).map(|lane| &lane.queue)
    }

    fn lane(&self, name: &str) -> Option<&HostedLane> {
        self.lanes.iter().find(|lane| lane.lane.name == name)
    }

    /// The queue that lands on `branch`: the leader's for the target, a
    /// lane's for its branch.
    pub(super) fn queue_onto(&self, branch: &str) -> Option<&MergeQueue> {
        if branch == self.spec.target {
            return Some(&self.leader);
        }
        self.lanes
            .iter()
            .find(|lane| lane.branch == branch)
            .map(|lane| &lane.queue)
    }

    /// The queue holding entry `id`, the leader's or a lane's.
    pub async fn queue_holding(&self, id: &EntryId) -> Option<MergeQueue> {
        let queues = std::iter::once(&self.leader).chain(self.lanes.iter().map(|l| &l.queue));
        for queue in queues {
            if queue.entries().await.iter().any(|entry| &entry.id == id) {
                return Some(queue.clone());
            }
        }
        None
    }

    /// Every lane's live entries and newest `finished` finished ones,
    /// each naming its lane.
    pub async fn lane_entries(&self, finished: usize) -> (Vec<MergeEntry>, u64) {
        let (mut entries, mut older) = (Vec::new(), 0);
        for lane in &self.lanes {
            let page = lane.queue.page(finished).await;
            entries.extend(page.entries.into_iter().map(|entry| MergeEntry {
                lane: Some(lane.lane.name.clone()),
                ..entry
            }));
            older += page.older;
        }
        (entries, older)
    }

    /// Queue `request`, a push, on its lane, under the leader's next id.
    ///
    /// # Errors
    /// A queue can't be read or saved.
    pub async fn route(&self, request: MergeRequest) -> Result<(String, Enqueued), QueueError> {
        let lane = match self.lane_with(&request.push.branch).await {
            Some(lane) => lane,
            None => {
                let files = self.files_of(&request.push).await;
                let waiting = self.waiting().await;
                let name = &pick(&self.topology, &files, &waiting).name;
                self.lane(name).ok_or_else(|| QueueError::Git {
                    command: "route".to_string(),
                    reason: format!("no lane {name}"),
                })?
            }
        };
        let enqueued = self.number(&lane.queue, request).await?;
        Ok((lane.lane.name.clone(), enqueued))
    }

    /// Queue `request` on `queue` under an id past every queue's.
    pub(super) async fn number(
        &self,
        queue: &MergeQueue,
        request: MergeRequest,
    ) -> Result<Enqueued, QueueError> {
        let _one = self.numbering.lock().await;
        let mut next = self.leader.next_seq().await?;
        for lane in &self.lanes {
            next = next.max(lane.queue.next_seq().await?);
        }
        queue.seed_ids(next.saturating_sub(1)).await?;
        queue.enqueue(request).await
    }

    /// The leaf lane with the newest entry of `branch`, if one has any.
    async fn lane_with(&self, branch: &str) -> Option<&HostedLane> {
        let mut newest: Option<(&HostedLane, u64)> = None;
        for lane in self
            .lanes
            .iter()
            .filter(|l| self.topology.is_leaf(&l.lane.name))
        {
            let entries = lane.queue.entries().await;
            let seq = entries
                .iter()
                .filter(|entry| entry.branch == branch)
                .filter_map(|entry| entry.id.seq())
                .max();
            if let Some(seq) = seq.filter(|&s| newest.is_none_or(|(_, n)| s > n)) {
                newest = Some((lane, seq));
            }
        }
        newest.map(|(lane, _)| lane)
    }

    /// Each lane's entries waiting or running, by name.
    async fn waiting(&self) -> HashMap<String, usize> {
        let mut waiting = HashMap::new();
        for lane in &self.lanes {
            let open = lane
                .queue
                .entries()
                .await
                .iter()
                .filter(|entry| !entry.status.is_finished())
                .count();
            waiting.insert(lane.lane.name.clone(), open);
        }
        waiting
    }

    /// The files `push` changes against the target; none when they can't
    /// be read, which routes it as a push of no area.
    async fn files_of(&self, push: &QueuedPush) -> Vec<String> {
        let top = &self.spec.top;
        let target = &self.spec.target;
        let (base, head) = match push.remote.as_deref() {
            Some(remote) => {
                let specs = [
                    format!("+refs/heads/{target}:{ROUTE_TARGET_REF}"),
                    format!("+refs/heads/{}:{ROUTE_REF}", push.branch),
                ];
                let args = [&git::FETCH_ARGS[..], &[remote, &specs[0], &specs[1]]].concat();
                if git::ok(top, &args, GIT_TIMEOUT).await.is_err() {
                    return Vec::new();
                }
                (ROUTE_TARGET_REF.to_string(), push.head.clone())
            }
            None => (format!("refs/heads/{target}"), push.head.clone()),
        };
        let range = format!("{base}...{head}");
        git::ok(top, &["diff", "--name-only", &range], GIT_TIMEOUT)
            .await
            .map(|listed| listed.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// Make each lane's branch the remote lacks at its parent's tip, top
    /// lanes first so a lane's parent is there before it; the ids of the
    /// lanes there are seeded first.
    async fn make_branches(&self) -> Result<(), QueueError> {
        let mut tips = self.tips().await?;
        self.seed_from_lanes(&tips).await?;
        let mut lanes: Vec<&HostedLane> = self.lanes.iter().collect();
        lanes.sort_by_key(|lane| self.topology.depth(&lane.lane.name));
        for lane in lanes {
            if tips.contains_key(&lane.branch) {
                continue;
            }
            let Some(from) = tips.get(&lane.parent).cloned() else {
                continue;
            };
            let spec = format!("{from}:refs/heads/{}", lane.branch);
            let absent = format!("--force-with-lease=refs/heads/{}:", lane.branch);
            let args = ["push", "--porcelain", &absent, &self.spec.remote, &spec];
            git::ok(&self.spec.top, &args, GIT_TIMEOUT).await?;
            tracing::info!(lane = %lane.lane.name, from = %crate::short_sha(&from), "Made a merge lane's branch");
            tips.insert(lane.branch.clone(), from);
        }
        Ok(())
    }

    /// Move the leader's next id past every id the lanes' histories name:
    /// on a fresh disk, the lanes' queue files are gone, but their
    /// landings are on their branches.
    async fn seed_from_lanes(&self, tips: &HashMap<String, String>) -> Result<(), QueueError> {
        let mut highest = None;
        for lane in self
            .lanes
            .iter()
            .filter(|lane| tips.contains_key(&lane.branch))
        {
            let seen = format!("{}/{}", super::feed::SEEN, lane.branch);
            let args = [
                "log",
                "--first-parent",
                "-n",
                "1000",
                "--format=%B",
                &seen,
                "--",
            ];
            let log = git::ok(&self.spec.top, &args, GIT_TIMEOUT).await?;
            highest = highest.max(crate::state::highest_landed_id(&log));
        }
        if let Some(landed) = highest {
            self.leader.seed_ids(landed).await?;
        }
        Ok(())
    }
}

/// Open `lane`'s queue in the clone `spec` names.
async fn open_lane(
    spec: &LaneHostSpec,
    topology: &Topology,
    lane: &Lane,
) -> Result<HostedLane, QueueError> {
    let repo = RepoPaths::of(&spec.top)
        .await?
        .with_work_root(&spec.work)
        .for_lane(&lane.name);
    let branch = lane.branch();
    let lease = RemoteLease::new(spec.top.clone(), &spec.remote, &spec.owner, spec.times)
        .on_ref(&lane_lease_ref(&lane.name));
    let lease = Arc::new(lease);
    let cache = repo.check_cache();
    let cache_env = vec![("CARGO_TARGET_DIR".to_string(), cache.display().to_string())];
    let integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked(&branch))
        .with_lease(Arc::clone(&lease))
        .with_check_env(cache_env)
        .with_ref_scope(&format!("lanes/{}", lane.name));
    let queue = MergeQueue::open(repo, Arc::new(integrator), Limits::default()).await?;
    Ok(HostedLane {
        lane: lane.clone(),
        parent: topology.parent_branch(lane, &spec.target),
        branch,
        queue,
        lease,
    })
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
