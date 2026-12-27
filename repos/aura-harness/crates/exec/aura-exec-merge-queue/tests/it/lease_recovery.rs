//! Real Git fences on disposable origins, without waiting for wall time.
#![allow(clippy::unwrap_used)]
use crate::lease::{landing, lease_on_origin, TIMES};
use crate::support::*;
use aura_exec_merge_queue::lease::{Fenced, LeaseTimes, Ownership, RemoteLease};
use aura_exec_merge_queue::ClaimState;
use chrono::{DateTime, Utc};
use tokio_util::sync::CancellationToken;

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000 + seconds, 0).unwrap()
}

fn desktop(world: &World, session: &str, seconds: i64) -> RemoteLease {
    RemoteLease::new(
        world.hub.clone(),
        "origin",
        &format!("hub:{session}:same-checkout"),
        LeaseTimes::default(),
    )
    .with_clock(Arc::new(move || at(seconds)))
}

async fn local(world: &World, lease: &Arc<RemoteLease>) -> MergeQueue {
    let repo = repo(world).await;
    let integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main"))
        .with_lease(Arc::clone(lease));
    MergeQueue::open(repo, Arc::new(integrator), Limits::default())
        .await
        .unwrap()
}

fn seed_epoch_77(world: &World, old: &RemoteLease) {
    // A rejected stage (managed/candidate/tests.rs) leaves the local grant intact.
    let empty = git(&world.hub, &["mktree"]);
    let record = serde_json::json!({"owner":old.owner(), "epoch":77, "expires_at":at(600)});
    let sha = git(
        &world.hub,
        &["commit-tree", &empty, "-m", &record.to_string()],
    );
    git(
        &world.hub,
        &["push", "origin", &format!("{sha}:refs/aura-queue/lease")],
    );
}

#[tokio::test]
async fn new_desktop_can_claim_and_hand_off_immediately_after_a_drained_shutdown() {
    if !has_git() {
        return;
    }
    let world = world();
    let old = Arc::new(desktop(&world, "session-a", 0));
    seed_epoch_77(&world, &old);
    let queue = local(&world, &old).await;
    let prior = Arc::clone(&old);
    assert!(queue.drain_for(std::time::Duration::from_secs(300)));
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (queue, stop) = (queue.clone(), shutdown.clone());
        async move { queue.run_desktop(stop.child_token(), stop, old).await }
    });
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while !matches!(
            queue.claim_note().map(|n| n.state),
            Some(ClaimState::Drained)
        ) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let next = desktop(&world, "session-b", 0);
    assert!(matches!(next.claim().await, Ownership::HeldBy { .. }));
    shutdown.cancel();
    task.await.unwrap();
    assert_eq!(
        lease_on_origin(&world).expires_at,
        DateTime::<Utc>::UNIX_EPOCH
    );
    assert_eq!(next.claim().await, Ownership::Owned);
    assert_eq!(lease_on_origin(&world).owner, next.owner());
    assert!(matches!(prior.claim().await, Ownership::HeldBy { .. }));
    assert!(queue.page(0).await.lease_releases.is_empty());
    // Only a subsequent verified handoff can enable the cloud writer.
    let transfer = next.transfer_to(78, "runner:cloud").await.unwrap();
    assert_eq!(transfer.epoch, 79);
    assert_eq!(next.peek().await.unwrap(), Some(transfer));
}

#[tokio::test]
async fn crash_boundary_honors_skew_and_legacy_readers_and_writers() {
    if !has_git() {
        return;
    }
    for (times, boundary) in [(LeaseTimes::default(), 240), (TIMES, 720)] {
        let world = world();
        let old = RemoteLease::new(world.hub.clone(), "origin", "hub:old", times)
            .with_clock(Arc::new(|| at(0)));
        assert_eq!(old.claim().await, Ownership::Owned);
        assert_eq!(lease_on_origin(&world).expires_at, at(600));
        assert!(matches!(
            desktop(&world, "next", boundary - 1).claim().await,
            Ownership::HeldBy { .. }
        ));
        let next = desktop(&world, "next", boundary);
        assert_eq!(next.claim().await, Ownership::Owned);
        let before = origin_main(&world);
        let stale = landing(&world, &world.hub, "aura/stale", "stale.txt");
        assert_eq!(
            old.push_fenced(&stale, "refs/heads/main").await.unwrap(),
            Fenced::NotOwner
        );
        assert_eq!(origin_main(&world), before);
    }
}

#[tokio::test]
async fn operator_takeover_requires_the_reviewed_revision_even_with_a_frozen_clock() {
    if !has_git() {
        return;
    }
    let world = world();
    let old = desktop(&world, "old", 0);
    let new = Arc::new(desktop(&world, "new", 0));
    let queue = local(&world, &new).await;
    assert_eq!(old.claim().await, Ownership::Owned);
    let (first, record) = new.snapshot().await.unwrap().unwrap();
    assert_eq!(old.claim().await, Ownership::Owned);
    let (second, renewal) = new.snapshot().await.unwrap().unwrap();
    assert_eq!(record, renewal);
    assert_ne!(first, second);
    assert!(queue
        .force_desktop_takeover(&new, &first, "ops", "restart")
        .await
        .is_err());
    assert!(queue
        .force_desktop_takeover(&new, &second, "ops", " ")
        .await
        .is_err());
    let done = queue
        .force_desktop_takeover(&new, &second, "ops", "restart")
        .await
        .unwrap();
    assert_eq!(done.holder, old.owner());
    assert_eq!(queue.page(0).await.lease_releases, vec![done]);
    assert!(matches!(old.claim().await, Ownership::HeldBy { .. }));
    new.transfer_to(2, "runner:cloud").await.unwrap();
    let (cloud, _) = new.snapshot().await.unwrap().unwrap();
    assert!(queue
        .force_desktop_takeover(&new, &cloud, "ops", "restart")
        .await
        .is_err());
}

#[tokio::test]
async fn legacy_writer_without_a_unique_token_cannot_be_forced() {
    if !has_git() {
        return;
    }
    let world = world();
    let empty = git(&world.hub, &["mktree"]);
    let record = serde_json::json!({"owner":"hub:legacy", "epoch":1, "expires_at":at(600)});
    let sha = git(
        &world.hub,
        &["commit-tree", &empty, "-m", &record.to_string()],
    );
    git(
        &world.hub,
        &["push", "origin", &format!("{sha}:refs/aura-queue/lease")],
    );
    let new = Arc::new(desktop(&world, "new", 0));
    let queue = local(&world, &new).await;
    assert!(queue
        .force_desktop_takeover(&new, &sha, "ops", "restart")
        .await
        .is_err());
    assert_eq!(new.snapshot().await.unwrap().unwrap().0, sha);
    assert!(matches!(
        desktop(&world, "new", 719).claim().await,
        Ownership::HeldBy { .. }
    ));
    assert_eq!(desktop(&world, "new", 720).claim().await, Ownership::Owned);
}
