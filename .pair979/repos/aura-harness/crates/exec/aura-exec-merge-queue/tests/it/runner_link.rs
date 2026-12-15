//! The hub as the client of its cloud runner: pushes go to the hub's
//! queue and on to the runner, the hub's queue (which the Queue tab
//! reads) mirrors the runner's, the hub lands only once the user stopped
//! the runner (never because it is gone, `docs/aura-in-the-cloud.md` P8),
//! and hands the queue back when the user asks for the cloud again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::lease::{Clock, LeaseTimes, Ownership, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, LinkState, QueueRunner, RunnerApi, RunnerError, RunnerLink,
    RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{Integrator, MergeEntry};
use chrono::{Duration, Utc};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use support::*;

/// The runner as the hub reaches it: through a network that can go down.
pub(crate) struct Remote {
    pub(crate) runner: tokio::sync::RwLock<Arc<QueueRunner>>,
    pub(crate) down: AtomicBool,
}

impl Remote {
    fn up(&self) -> Result<(), RunnerError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(RunnerError("connection refused".to_string()));
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl RunnerApi for Remote {
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.up()?;
        RunnerApi::start(self.runner.read().await.as_ref(), spec).await
    }
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        self.up()?;
        RunnerApi::enqueue(self.runner.read().await.as_ref(), request).await
    }
    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        self.up()?;
        RunnerApi::page(self.runner.read().await.as_ref(), finished).await
    }
    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        self.up()?;
        RunnerApi::handoff(self.runner.read().await.as_ref(), entries).await
    }
    async fn drain(&self, hold: std::time::Duration) -> Result<bool, RunnerError> {
        self.up()?;
        RunnerApi::drain(self.runner.read().await.as_ref(), hold).await
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.up()?;
        RunnerApi::release(self.runner.read().await.as_ref()).await
    }
    async fn act(
        &self,
        request: &aura_exec_merge_queue::runner::ActRequest,
    ) -> Result<aura_exec_merge_queue::runner::ActAnswer, RunnerError> {
        self.up()?;
        RunnerApi::act(self.runner.read().await.as_ref(), request).await
    }
    async fn preship_start(
        &self,
        request: &aura_exec_merge_queue::runner::PreshipRequest,
    ) -> Result<aura_exec_merge_queue::runner::PreshipJob, RunnerError> {
        self.up()?;
        RunnerApi::preship_start(self.runner.read().await.as_ref(), request).await
    }
    async fn preship_status(
        &self,
        id: &str,
    ) -> Result<Option<aura_exec_merge_queue::runner::PreshipJob>, RunnerError> {
        self.up()?;
        RunnerApi::preship_status(self.runner.read().await.as_ref(), id).await
    }
}

pub(crate) fn runner_spec(world: &World) -> RunnerSpec {
    RunnerSpec {
        repository_id: None,
        repo: world.hub.clone(),
        work: world.root.path().join("runner-work"),
        remote: "origin".to_string(),
        owner: "runner:r1".to_string(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Unconfined,
    }
}

pub(crate) async fn start_runner(world: &World) -> Arc<QueueRunner> {
    Arc::new(
        QueueRunner::start(runner_spec(world), None, LeaseTimes::default())
            .await
            .unwrap(),
    )
}

pub(crate) struct Hub {
    pub(crate) queue: MergeQueue,
    pub(crate) processor: Processor,
    pub(crate) integrator: Arc<GitIntegrator>,
    pub(crate) lease: Arc<RemoteLease>,
    pub(crate) clock: Arc<AtomicI64>,
    pub(crate) gate: Arc<AtomicBool>,
    pub(crate) link: RunnerLink,
}

/// The hub, in a clone of its own, linked to `remote`.
pub(crate) async fn hub(world: &World, remote: Arc<impl RunnerApi + 'static>) -> Hub {
    let path: PathBuf = world.root.path().join("hub2");
    git(
        world.root.path(),
        &[
            "clone",
            "-q",
            world.origin.to_str().unwrap(),
            path.to_str().unwrap(),
        ],
    );
    let repo = RepoPaths::of(&path)
        .await
        .unwrap()
        .with_work_root(&world.root.path().join("hub-work"));
    let clock = Arc::new(AtomicI64::new(0));
    let offset = Arc::clone(&clock);
    let dated: Clock =
        Arc::new(move || Utc::now() + Duration::minutes(offset.load(Ordering::SeqCst)));
    let gate = Arc::new(AtomicBool::new(false));
    let lease = Arc::new(
        RemoteLease::new(repo.top.clone(), "origin", "hub:h1", LeaseTimes::default())
            .with_clock(dated)
            .with_takeover_gate(Arc::clone(&gate)),
    );
    let integrator = Arc::new(
        GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main"))
            .with_lease(Arc::clone(&lease)),
    );
    let queue = MergeQueue::open(repo, integrator.clone(), Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    let link = RunnerLink::new(remote, queue.clone(), Arc::clone(&lease), Arc::clone(&gate));
    Hub {
        queue,
        processor,
        integrator,
        lease,
        clock,
        gate,
        link,
    }
}

pub(crate) async fn status_in(entries: &[MergeEntry], branch: &str) -> Option<MergeStatus> {
    entries
        .iter()
        .rev()
        .find(|entry| entry.branch == branch)
        .map(|entry| entry.status)
}

/// Wait until the runner has `branch` merged; panics after a minute.
pub(crate) async fn runner_merged(runner: &QueueRunner, branch: &str) {
    for _ in 0..1200 {
        let page = runner.page(100).await;
        if status_in(&page.entries, branch).await == Some(MergeStatus::Merged) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the runner never merged {branch}");
}

#[tokio::test]
async fn the_queue_tab_reads_the_runners_state_through_the_hubs_queue() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, remote).await;

    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    runner_merged(&runner, "aura/a").await;
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);

    // The page the Queue tab is built from is the hub's own queue's.
    let page = hub.queue.page(10).await;
    assert_eq!(
        status_in(&page.entries, "aura/a").await,
        Some(MergeStatus::Merged)
    );
    let mirrored = page.entries.iter().find(|e| e.branch == "aura/a").unwrap();
    assert!(mirrored.merged.is_some());
    // The hub doesn't land while its runner does.
    assert_ne!(hub.integrator.own_landing().await, Ownership::Owned);
    assert!(!hub.lease.holds().await);
    runner.stop().await;
}

/// The runner's machine goes away with `aura/a` landed: a push still
/// reaches the hub, which waits for the runner however many polls miss
/// and however long ago its lease expired (`docs/aura-in-the-cloud.md`
/// P8). Only the user's choice to land here ([`RunnerLink::take_local`])
/// lets the hub take the lease and land.
pub(crate) async fn land_here_by_hand(
    world: &World,
    hub: &Hub,
    remote: &Remote,
    runner: &QueueRunner,
) {
    runner.stop().await;
    remote.down.store(true, Ordering::SeqCst);
    hub.link
        .forward(agent_pushes(world, "aura/b", "b.txt", "b\n"))
        .await
        .unwrap();
    for misses in 1..=10 {
        assert_eq!(hub.link.sync(10).await, LinkState::Unreachable { misses });
    }
    // Long after the runner's lease expired, the hub still doesn't land.
    hub.clock.store(13, Ordering::SeqCst);
    assert!(!hub.gate.load(Ordering::SeqCst), "no miss opens the gate");
    assert_eq!(hub.integrator.own_landing().await, Ownership::Standby);
    let waiting = hub.queue.entries().await;
    assert_eq!(
        status_in(&waiting, "aura/b").await,
        Some(MergeStatus::Queued),
        "the push waits for the runner"
    );
    // The user lands here: the hub takes the expired lease.
    hub.link.take_local();
    assert_eq!(hub.link.sync(10).await, LinkState::Stopped);
    assert_eq!(hub.integrator.own_landing().await, Ownership::Owned);
    let landed = hub.processor.process_next().await.unwrap().unwrap();
    assert_eq!(
        (landed.branch.as_str(), landed.status),
        ("aura/b", MergeStatus::Merged)
    );
}

/// A new link of `hub` to `remote`, as the user's request for the cloud
/// again makes one: its gate starts shut.
pub(crate) fn relink(hub: &Hub, remote: Arc<impl RunnerApi + 'static>) -> RunnerLink {
    RunnerLink::new(
        remote,
        hub.queue.clone(),
        Arc::clone(&hub.lease),
        Arc::clone(&hub.gate),
    )
}

#[tokio::test]
async fn an_unreachable_runner_keeps_merges_waiting_until_the_user_lands_here_and_back() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let before = origin_main(&world);
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, Arc::clone(&remote)).await;
    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    runner_merged(&runner, "aura/a").await;
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);

    land_here_by_hand(&world, &hub, &remote, &runner).await;

    // The runner comes back and the user asks for the cloud again: the
    // hub hands the lease and its queue back.
    let back = start_runner(&world).await;
    *remote.runner.write().await = Arc::clone(&back);
    remote.down.store(false, Ordering::SeqCst);
    let link = relink(&hub, Arc::clone(&remote));
    // A readable page alone isn't a successful import. Make the runner's
    // queue unwritable and verify the hub keeps its lease for a retry.
    let file = back
        .queue()
        .repo()
        .queue_dir()
        .join(aura_exec_merge_queue::QUEUE_FILE);
    let saved = file.with_extension("saved");
    std::fs::rename(&file, &saved).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(link.sync(10).await, LinkState::HandingBack);
    assert!(hub.lease.holds().await);
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(saved, file).unwrap();
    assert_eq!(link.sync(10).await, LinkState::Runner);
    assert!(!hub.lease.holds().await);
    assert_eq!(hub.integrator.own_landing().await, Ownership::Standby);
    let page = back.page(10).await;
    assert_eq!(
        status_in(&page.entries, "aura/b").await,
        Some(MergeStatus::Merged)
    );

    // Two entries, two moves of main: nothing landed twice.
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    assert_eq!(moves.lines().take_while(|sha| *sha != before).count(), 2);
    back.stop().await;
}

#[tokio::test]
async fn the_hub_waits_for_its_runner_until_it_is_stopped() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, Arc::clone(&remote)).await;
    let link = RunnerLink::new(
        Arc::clone(&remote) as Arc<dyn RunnerApi>,
        hub.queue.clone(),
        Arc::clone(&hub.lease),
        Arc::clone(&hub.gate),
    );
    link.forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    runner_merged(&runner, "aura/a").await;
    assert_eq!(link.sync(10).await, LinkState::Runner);

    // The runner's machine goes away with a push waiting.
    runner.stop().await;
    remote.down.store(true, Ordering::SeqCst);
    link.forward(agent_pushes(&world, "aura/b", "b.txt", "b\n"))
        .await
        .unwrap();
    for misses in 1..=5 {
        assert_eq!(link.sync(10).await, LinkState::Unreachable { misses });
    }
    // Long after the runner's lease expired, the hub still doesn't land.
    hub.clock.store(60, Ordering::SeqCst);
    assert!(!hub.gate.load(Ordering::SeqCst));
    assert_eq!(hub.integrator.own_landing().await, Ownership::Standby);

    // Stopped, the runner leaves the queue to the hub, which lands it.
    assert!(link.stop().await.is_err(), "the runner can't be told");
    assert_eq!(hub.integrator.own_landing().await, Ownership::Owned);
    let landed = hub.processor.process_next().await.unwrap().unwrap();
    assert_eq!(
        (landed.branch.as_str(), landed.status),
        ("aura/b", MergeStatus::Merged)
    );
}

#[tokio::test]
async fn a_change_by_hand_reaches_the_runner_and_the_hubs_queue() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, remote).await;
    let hold = aura_exec_merge_queue::QueueAction::Hold {
        reason: "main is being fixed".to_string(),
    };
    let done = hub.link.act(hold, "COO2").await.unwrap();
    assert!(done.is_ok(), "{done:?}");
    let on_runner = runner.queue().page(0).await.paused.map(|p| p.by);
    assert_eq!(on_runner.as_deref(), Some("COO2"), "the runner holds");
    let on_hub = hub.queue.page(0).await.paused.map(|p| p.reason);
    assert_eq!(
        on_hub.as_deref(),
        Some("main is being fixed"),
        "the tab shows it"
    );
    let resumed = hub
        .link
        .act(aura_exec_merge_queue::QueueAction::Resume, "user")
        .await
        .unwrap();
    assert!(resumed.is_ok());
    assert!(runner.queue().page(0).await.paused.is_none());
}

#[tokio::test]
async fn a_change_by_hand_finds_the_runners_own_entry_and_reaches_a_lost_runner_later() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, Arc::clone(&remote)).await;
    let hub_id = queue_b_behind_an_entry_only_the_runner_has(&world, &runner, &hub).await;
    let cancel = aura_exec_merge_queue::QueueAction::Cancel { id: hub_id.clone() };
    let done = hub.link.act(cancel.clone(), "user").await.unwrap().unwrap();
    assert_eq!(done.said, format!("{hub_id} cancelled"), "in the hub's id");
    let on_runner = runner.queue().entries().await;
    assert_eq!(
        status_in(&on_runner, "aura/b").await,
        Some(MergeStatus::Failed),
        "b cancelled there"
    );
    assert_eq!(
        status_in(&on_runner, "aura/only-runner").await,
        Some(MergeStatus::Queued),
        "not the entry that has b's id on the hub"
    );

    remote.down.store(true, Ordering::SeqCst);
    let requeue = aura_exec_merge_queue::QueueAction::Requeue { id: hub_id };
    let lost = hub.link.act(requeue, "user").await.unwrap();
    assert!(lost.is_ok(), "made on the hub, kept for the runner");
    let on_hub = hub.queue.entries().await;
    assert_eq!(
        status_in(&on_hub, "aura/b").await,
        Some(MergeStatus::Queued)
    );

    remote.down.store(false, Ordering::SeqCst);
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    let on_runner = runner.queue().entries().await;
    assert_eq!(
        status_in(&on_runner, "aura/b").await,
        Some(MergeStatus::Queued),
        "queued again there once it answered"
    );
    let on_hub = hub.queue.entries().await;
    assert_eq!(
        status_in(&on_hub, "aura/b").await,
        Some(MergeStatus::Queued),
        "the mirror keeps it"
    );
}

/// Hold the queue, queue `aura/b` through the hub, after an entry only the
/// runner has, so their ids differ; `aura/b`'s id on the hub.
async fn queue_b_behind_an_entry_only_the_runner_has(
    world: &World,
    runner: &QueueRunner,
    hub: &Hub,
) -> aura_exec_merge_queue::EntryId {
    runner
        .queue()
        .enqueue(agent_pushes(world, "aura/only-runner", "o.txt", "o\n"))
        .await
        .unwrap();
    let hold = aura_exec_merge_queue::QueueAction::Hold {
        reason: "hold".to_string(),
    };
    hub.link.act(hold, "user").await.unwrap().unwrap();
    hub.link
        .forward(agent_pushes(world, "aura/b", "b.txt", "b\n"))
        .await
        .unwrap();
    hub.queue
        .entries()
        .await
        .into_iter()
        .find(|e| e.branch == "aura/b")
        .map(|e| e.id)
        .unwrap()
}
