//! The landing lease on a bare origin: two queues of one repo (the cloud
//! runner's and the hub's) never both hold it, a queue that lost it moves
//! nothing, a hub that takes over from an unreachable runner lands every
//! entry exactly once, and a hub restarted with its runner on lets go of
//! the lease its earlier run held, so the runner lands at once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::lease::{
    Clock, Fenced, LeaseRecord, LeaseTimes, Ownership, RemoteLease, UNREADABLE_OWNER,
};
use aura_exec_merge_queue::Integrator;
use chrono::{Duration, Utc};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use support::*;

pub(crate) const TIMES: LeaseTimes = LeaseTimes {
    ttl: Duration::minutes(10),
    skew: Duration::minutes(2),
};

/// A clock `offset` minutes ahead of the system's.
pub(crate) fn clock(offset: &Arc<AtomicI64>) -> Clock {
    let offset = Arc::clone(offset);
    Arc::new(move || Utc::now() + Duration::minutes(offset.load(Ordering::SeqCst)))
}

/// A second clone of origin: the other queue's.
pub(crate) fn second_clone(world: &World, name: &str) -> PathBuf {
    let path = world.root.path().join(name);
    git(
        world.root.path(),
        &[
            "clone",
            "-q",
            world.origin.to_str().unwrap(),
            path.to_str().unwrap(),
        ],
    );
    path
}

/// The agent's commit on `branch`, fetched into `clone` too.
pub(crate) fn landing(world: &World, clone: &Path, branch: &str, file: &str) -> String {
    let head = agent_pushes(world, branch, file, "x\n").push.head;
    git(clone, &["fetch", "-q", "origin", branch]);
    head
}

fn main_moves(world: &World, before: &str) -> usize {
    git(&world.origin, &["reflog", "show", "--format=%H", "main"])
        .lines()
        .take_while(|sha| *sha != before)
        .count()
}

#[tokio::test]
async fn only_one_queue_holds_the_lease_and_one_that_lost_it_moves_nothing() {
    if !has_git() {
        return;
    }
    let world = world();
    let hub_clone = second_clone(&world, "hub2");
    let (runner_clock, hub_clock) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)));
    let runner = RemoteLease::new(world.hub.clone(), "origin", "runner:r1", TIMES)
        .with_clock(clock(&runner_clock));
    let hub = RemoteLease::new(hub_clone.clone(), "origin", "hub:h1", TIMES)
        .with_clock(clock(&hub_clock));

    assert_eq!(runner.claim().await, Ownership::Owned);
    assert!(matches!(hub.claim().await, Ownership::HeldBy { owner, .. } if owner == "runner:r1"));
    assert_eq!(runner.claim().await, Ownership::Owned, "renewed");
    // Expired, but within the margin for clocks that disagree.
    hub_clock.store(11, Ordering::SeqCst);
    assert!(matches!(hub.claim().await, Ownership::HeldBy { .. }));
    hub_clock.store(13, Ordering::SeqCst);
    assert_eq!(hub.claim().await, Ownership::Owned);

    let before = origin_main(&world);
    let commit = landing(&world, &world.hub, "aura/a", "a.txt");
    git(&hub_clone, &["fetch", "-q", "origin", "aura/a"]);
    assert_eq!(
        runner
            .push_fenced(&commit, "refs/heads/main")
            .await
            .unwrap(),
        Fenced::NotOwner
    );
    assert_eq!(origin_main(&world), before, "a stale owner moves nothing");
    assert!(matches!(runner.claim().await, Ownership::HeldBy { owner, .. } if owner == "hub:h1"));

    assert_eq!(
        hub.push_fenced(&commit, "refs/heads/main").await.unwrap(),
        Fenced::Pushed
    );
    assert_eq!(origin_main(&world), commit);
    // Never forced: a commit that isn't on top of the target is turned down.
    let off_base = landing(&world, &hub_clone, "aura/b", "b.txt");
    assert_eq!(
        hub.push_fenced(&off_base, "refs/heads/main").await.unwrap(),
        Fenced::Moved
    );
    assert_eq!(origin_main(&world), commit);
}

#[tokio::test]
async fn a_restarted_hub_lets_its_earlier_runs_lease_go_to_the_runner_at_once() {
    if !has_git() {
        return;
    }
    let world = world();
    let hub_clone = second_clone(&world, "hub2");
    let now = Arc::new(AtomicI64::new(0));
    let gated = |gate: &Arc<AtomicBool>| {
        RemoteLease::new(hub_clone.clone(), "origin", "hub:h1", TIMES)
            .with_clock(clock(&now))
            .with_takeover_gate(Arc::clone(gate))
    };
    // The hub lands (its runner stopped), then its runner starts again:
    // a lease it holds itself it keeps renewing until it hands it back.
    let gate = Arc::new(AtomicBool::new(true));
    let earlier = gated(&gate);
    assert_eq!(earlier.claim().await, Ownership::Owned);
    gate.store(false, Ordering::SeqCst);
    assert_eq!(earlier.claim().await, Ownership::Owned, "renewed");
    let before = origin_main(&world);
    let commit = landing(&world, &hub_clone, "aura/a", "a.txt");

    // The app restarts with its runner on: the lease names the hub and is
    // live, but this run doesn't hold it. It lets it go, dated expired.
    let restarted = gated(&Arc::new(AtomicBool::new(false)));
    assert_eq!(restarted.claim().await, Ownership::Standby);
    assert!(!restarted.holds().await);
    let released = lease_on_origin(&world);
    assert_eq!(released.owner, "hub:h1");
    assert_eq!(released.expires_at, chrono::DateTime::<Utc>::UNIX_EPOCH);
    // A lease let go of already is left as it is.
    let lease_sha = || git(&world.origin, &["rev-parse", "refs/aura-queue/lease"]);
    let sha = lease_sha();
    assert_eq!(restarted.claim().await, Ownership::Standby);
    assert_eq!(lease_sha(), sha, "no push for a released lease");

    // The runner takes it on its next poll, not twelve minutes later.
    let runner =
        RemoteLease::new(world.hub.clone(), "origin", "runner:r1", TIMES).with_clock(clock(&now));
    assert_eq!(runner.claim().await, Ownership::Owned);
    // The earlier run, were it alive, lands nothing on the lease it lost.
    assert_eq!(
        earlier
            .push_fenced(&commit, "refs/heads/main")
            .await
            .unwrap(),
        Fenced::NotOwner
    );
    assert_eq!(origin_main(&world), before);
    assert!(
        matches!(restarted.claim().await, Ownership::HeldBy { owner, .. } if owner == "runner:r1")
    );
}

/// A queue in `clone` landing only while it holds the lease as `owner`.
pub(crate) async fn leased_queue(
    world: &World,
    clone: &Path,
    owner: &str,
    offset: &Arc<AtomicI64>,
) -> (MergeQueue, Processor, Arc<GitIntegrator>) {
    let work = world
        .root
        .path()
        .join(format!("work-{}", owner.replace(':', "-")));
    let repo = RepoPaths::of(clone).await.unwrap().with_work_root(&work);
    let lease =
        RemoteLease::new(repo.top.clone(), "origin", owner, TIMES).with_clock(clock(offset));
    let integrator = Arc::new(
        GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main"))
            .with_lease(Arc::new(lease)),
    );
    let queue = MergeQueue::open(repo, integrator.clone(), Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    (queue, processor, integrator)
}

async fn status_of(queue: &MergeQueue, branch: &str) -> (MergeStatus, u32) {
    let entries = queue.entries().await;
    let entry = entries.iter().find(|entry| entry.branch == branch).unwrap();
    (entry.status, entry.attempts)
}

#[tokio::test]
async fn a_hub_taking_over_from_an_unreachable_runner_lands_each_entry_once() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let hub_clone = second_clone(&world, "hub2");
    let (runner_clock, hub_clock) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)));
    let (runner, runner_processor, runner_lands) =
        leased_queue(&world, &world.hub, "runner:r1", &runner_clock).await;
    let (hub, hub_processor, hub_lands) =
        leased_queue(&world, &hub_clone, "hub:h1", &hub_clock).await;
    let before = origin_main(&world);
    // The hub keeps every push it forwards to the runner.
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
    ] {
        let request = agent_pushes(&world, branch, file, "x\n");
        runner.enqueue(request.clone()).await.unwrap();
        hub.enqueue(request).await.unwrap();
    }

    assert_eq!(runner_lands.own_landing().await, Ownership::Owned);
    runner_processor.process_next().await.unwrap();
    assert_eq!(status_of(&runner, "aura/a").await.0, MergeStatus::Merged);

    // The runner goes quiet. Its lease is live: the hub waits.
    assert!(matches!(
        hub_lands.own_landing().await,
        Ownership::HeldBy { .. }
    ));
    hub_clock.store(13, Ordering::SeqCst);
    assert_eq!(hub_lands.own_landing().await, Ownership::Owned);
    // `aura/a` landed already: the hub records it, moving nothing.
    hub_processor.process_next().await.unwrap();
    assert_eq!(status_of(&hub, "aura/a").await.0, MergeStatus::Merged);
    assert_eq!(main_moves(&world, &before), 1);
    hub_processor.process_next().await.unwrap();
    assert_eq!(status_of(&hub, "aura/b").await.0, MergeStatus::Merged);

    // The runner comes back with a stale lease: `aura/b` is on main, so
    // it only records it; `aura/c` it can't land.
    runner_processor.process_next().await.unwrap();
    assert_eq!(status_of(&runner, "aura/b").await.0, MergeStatus::Merged);
    let held = runner_processor.process_next().await.unwrap().unwrap();
    assert_eq!(held.status, MergeStatus::Queued);
    assert_eq!(held.attempts, 0, "losing the lease costs no attempt");
    let page = runner.page(10).await;
    assert!(page.held.unwrap_or_default().contains("landing lease"));
    assert_eq!(main_moves(&world, &before), 2);

    hub_processor.process_next().await.unwrap();
    assert_eq!(status_of(&hub, "aura/c").await.0, MergeStatus::Merged);
    // Three entries, three moves of main, each to a commit one queue
    // tested.
    assert_eq!(main_moves(&world, &before), 3);
}

/// The lease record on origin now.
pub(crate) fn lease_on_origin(world: &World) -> LeaseRecord {
    let message = git(
        &world.origin,
        &["log", "-1", "--format=%B", "refs/aura-queue/lease"],
    );
    serde_json::from_str(&message).unwrap()
}

#[tokio::test]
async fn a_lease_its_holder_never_released_is_taken_over_once_it_expired() {
    if !has_git() {
        return;
    }
    let world = world();
    let now = Arc::new(AtomicI64::new(0));
    // A runner takes the lease and goes away without releasing it.
    let gone =
        RemoteLease::new(world.hub.clone(), "origin", "runner:r1", TIMES).with_clock(clock(&now));
    assert_eq!(gone.claim().await, Ownership::Owned);
    drop(gone);

    // Another runner waits out its expiry and the skew, then takes it.
    let next = RemoteLease::new(second_clone(&world, "r2"), "origin", "runner:r2", TIMES)
        .with_clock(clock(&now));
    now.store(11, Ordering::SeqCst);
    assert!(matches!(next.claim().await, Ownership::HeldBy { owner, .. } if owner == "runner:r1"));
    now.store(13, Ordering::SeqCst);
    assert_eq!(next.claim().await, Ownership::Owned);
    assert_eq!(lease_on_origin(&world).epoch, 2);
    drop(next);

    // So does a hub whose gate is open (its runner stopped); one whose
    // gate is shut never takes it.
    let hub_clone = second_clone(&world, "hub2");
    let shut = RemoteLease::new(hub_clone.clone(), "origin", "hub:h1", TIMES)
        .with_clock(clock(&now))
        .with_takeover_gate(Arc::new(AtomicBool::new(false)));
    let open = RemoteLease::new(hub_clone, "origin", "hub:h1", TIMES)
        .with_clock(clock(&now))
        .with_takeover_gate(Arc::new(AtomicBool::new(true)));
    now.store(26, Ordering::SeqCst);
    assert_eq!(shut.claim().await, Ownership::Standby);
    assert_eq!(open.claim().await, Ownership::Owned);
    let record = lease_on_origin(&world);
    assert_eq!((record.owner.as_str(), record.epoch), ("hub:h1", 3));
}

#[tokio::test]
async fn an_unreadable_lease_is_held_until_its_commit_is_old_then_taken() {
    if !has_git() {
        return;
    }
    let world = world();
    let empty = git(&world.hub, &["mktree"]);
    let junk = git(&world.hub, &["commit-tree", &empty, "-m", "not a lease"]);
    let spec = format!("{junk}:refs/aura-queue/lease");
    git(&world.hub, &["push", "-q", "origin", &spec]);
    let now = Arc::new(AtomicI64::new(0));
    let runner =
        RemoteLease::new(world.hub.clone(), "origin", "runner:r1", TIMES).with_clock(clock(&now));
    let held = |ownership: &Ownership| matches!(ownership, Ownership::HeldBy { owner, .. } if owner == UNREADABLE_OWNER);
    assert!(held(&runner.claim().await));
    now.store(11, Ordering::SeqCst);
    assert!(held(&runner.claim().await), "within the skew");
    now.store(13, Ordering::SeqCst);
    assert_eq!(runner.claim().await, Ownership::Owned);
    let record = lease_on_origin(&world);
    assert_eq!((record.owner.as_str(), record.epoch), ("runner:r1", 1));
}

/// Disposable readiness observations only: never accepted by a live controller.
#[derive(Clone, Copy)]
struct Candidate<'a> {
    identity: &'a str,
    build: &'a str,
    origin: &'a Path,
    target: &'a str,
    healthy: bool,
}

impl Candidate<'_> {
    fn ready(self, expected: &Self, incumbent: &RemoteLease) -> bool {
        self.identity != incumbent.owner()
            && self.identity == expected.identity
            && self.build == expected.build
            && self.origin == expected.origin
            && self.target == expected.target
            && self.healthy
    }
}

#[tokio::test]
async fn staged_successor_cannot_write_before_handoff_or_after_rollback() {
    assert!(has_git());
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let before = origin_main(&world);
    let clone = second_clone(&world, "candidate");
    let old = RemoteLease::new(world.hub.clone(), "origin", "runner:old", TIMES);
    let next = RemoteLease::new(clone.clone(), "origin", "runner:next", TIMES);
    let commit = landing(&world, &world.hub, "aura/disposable", "work.txt");
    git(&clone, &["fetch", "-q", "origin", "aura/disposable"]);
    let target = "refs/heads/main";
    let expected = Candidate {
        identity: next.owner(),
        origin: &world.origin,
        target,
        build: "approved",
        healthy: true,
    };
    assert_eq!(old.claim().await, Ownership::Owned);
    check_rejections(expected, &old, &next, &clone, &commit).await;
    assert!(expected.ready(&expected, &old));
    old.release().await.unwrap();
    assert_eq!(next.claim().await, Ownership::Owned);
    assert_eq!(
        old.push_fenced(&commit, target).await.unwrap(),
        Fenced::NotOwner
    );
    assert_eq!(origin_main(&world), before);
    next.release().await.unwrap();
    assert_eq!(old.claim().await, Ownership::Owned);
    assert_eq!(
        next.push_fenced(&commit, target).await.unwrap(),
        Fenced::NotOwner
    );
    assert_eq!(
        old.push_fenced(&commit, target).await.unwrap(),
        Fenced::Pushed
    );
    assert_eq!(origin_main(&world), commit);
    assert_eq!(main_moves(&world, &before), 1);
}

async fn check_rejections(
    expected: Candidate<'_>,
    old: &RemoteLease,
    next: &RemoteLease,
    clone: &Path,
    commit: &str,
) {
    for bad in [
        Candidate {
            identity: old.owner(),
            ..expected
        },
        Candidate {
            build: "other",
            ..expected
        },
        Candidate {
            target: "wrong",
            ..expected
        },
        Candidate {
            origin: clone,
            ..expected
        },
        Candidate {
            healthy: false,
            ..expected
        },
    ] {
        assert!(!bad.ready(&expected, old));
        assert!(old.holds().await);
        assert!(matches!(next.claim().await, Ownership::HeldBy { .. }));
        assert_eq!(
            next.push_fenced(commit, expected.target).await.unwrap(),
            Fenced::NotOwner
        );
    }
}
