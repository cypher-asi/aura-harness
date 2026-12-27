//! Releasing a stale landing lease by hand (`MergeQueue::release_lease`):
//! a lease whose holder stopped renewing it is released with who and
//! why, a live one is refused and left as it is, one renewed while it is
//! released is refused too, and the queue waiting on it starts its next
//! entry at once, not a poll later.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::lease::{clock, lease_on_origin, second_clone, TIMES};
use crate::support::*;
use aura_exec_merge_queue::lease::{Fenced, Ownership, Released, RemoteLease};
use aura_exec_merge_queue::ClaimState;
use chrono::{DateTime, Utc};
use std::sync::atomic::AtomicI64;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The hub's queue for `world`, landing only while it holds the lease as
/// `hub:new`, on the system's clock; and that lease.
async fn leased(world: &World) -> (MergeQueue, Arc<RemoteLease>) {
    let repo = repo(world).await;
    let lease = Arc::new(RemoteLease::new(
        repo.top.clone(),
        "origin",
        "hub:new",
        TIMES,
    ));
    let integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main"))
        .with_lease(Arc::clone(&lease));
    let queue = MergeQueue::open(repo, Arc::new(integrator), Limits::default())
        .await
        .unwrap();
    (queue, lease)
}

/// A queue of another clone holding the lease as `hub:old`, on a clock
/// `minutes` off the system's: one 5 behind last renewed 5 minutes ago.
async fn holder(world: &World, minutes: i64) -> RemoteLease {
    let offset = Arc::new(AtomicI64::new(minutes));
    let old = RemoteLease::new(second_clone(world, "old"), "origin", "hub:old", TIMES)
        .with_clock(clock(&offset));
    assert_eq!(old.claim().await, Ownership::Owned);
    old
}

fn lease_sha(world: &World) -> String {
    git(&world.origin, &["rev-parse", "refs/aura-queue/lease"])
}

#[tokio::test]
async fn a_stale_lease_is_released_with_who_and_why_and_its_holder_lands_nothing() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, lease) = leased(&world).await;
    let old = holder(&world, -5).await;
    let commit = crate::lease::landing(&world, &world.root.path().join("old"), "aura/a", "a.txt");
    let before = origin_main(&world);

    let release = queue
        .release_lease(&lease, "COO2", "its run was cut off by a restart")
        .await
        .unwrap()
        .unwrap();

    assert_eq!((release.holder.as_str(), release.epoch), ("hub:old", 1));
    assert_eq!(release.by, "COO2");
    let on_origin = lease_on_origin(&world);
    assert_eq!((on_origin.owner.as_str(), on_origin.epoch), ("hub:old", 1));
    assert_eq!(on_origin.expires_at, DateTime::<Utc>::UNIX_EPOCH);
    let page = queue.page(10).await;
    assert_eq!(page.lease_releases, vec![release]);
    assert_eq!(
        page.lease_releases[0].reason,
        "its run was cut off by a restart"
    );
    // The waiting queue takes it; the old holder, were it alive, can't land.
    assert_eq!(lease.claim().await, Ownership::Owned);
    assert_eq!(
        old.push_fenced(&commit, "refs/heads/main").await.unwrap(),
        Fenced::NotOwner
    );
    assert_eq!(origin_main(&world), before);
}

#[tokio::test]
async fn a_live_lease_is_refused_and_left_as_it_is() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, lease) = leased(&world).await;
    let _old = holder(&world, 0).await;
    let sha = lease_sha(&world);

    let refused = queue
        .release_lease(&lease, "COO2", "it looks stuck")
        .await
        .unwrap()
        .unwrap_err();

    assert!(refused.0.contains("hub:old is alive"), "{refused}");
    assert!(refused.0.contains("renewed the lease"), "{refused}");
    assert_eq!(lease_sha(&world), sha, "nothing pushed");
    assert!(queue.page(10).await.lease_releases.is_empty());
    let no_reason = queue.release_lease(&lease, "COO2", " ").await.unwrap();
    assert!(no_reason.is_err_and(|why| why.0.contains("reason")));
}

#[tokio::test]
async fn a_lease_renewed_while_it_is_released_is_left_to_its_holder() {
    if !has_git() {
        return;
    }
    let world = world();
    let (_queue, lease) = leased(&world).await;
    let old = holder(&world, -5).await;
    let judged = lease.peek().await.unwrap().unwrap();
    // The holder renews between the read and the release.
    assert_eq!(old.claim().await, Ownership::Owned);
    let renewed = lease_sha(&world);

    let released = lease.release_stale(&judged).await.unwrap();

    assert!(
        matches!(&released, Released::Changed(Some(now)) if now.owner == "hub:old" && now != &judged),
        "{released:?}"
    );
    assert_eq!(lease_sha(&world), renewed, "nothing pushed");
}

#[tokio::test]
async fn the_next_entry_starts_at_once_after_a_release() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, lease) = leased(&world).await;
    let _old = holder(&world, -5).await;
    queue
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });
    let held = until(
        &queue,
        Duration::from_secs(60),
        |state| matches!(state, ClaimState::LeaseHeld { holder, .. } if holder == "hub:old"),
    );
    assert!(held.await, "the queue waits on the stale lease");

    let release = queue.release_lease(&lease, "COO2", "stale").await.unwrap();
    assert!(release.is_ok(), "{release:?}");
    // Well before the next poll (15 s) would have claimed it.
    let claimed = until(&queue, Duration::from_secs(10), |state| {
        !matches!(state, ClaimState::LeaseHeld { .. })
    });
    assert!(claimed.await, "claimed at once");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    while queue.entries().await[0].status != MergeStatus::Merged {
        assert!(
            tokio::time::Instant::now() < deadline,
            "aura/a never landed"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(lease_on_origin(&world).owner, "hub:new");
    cancel.cancel();
    running.await.unwrap();
}

/// Whether the queue's processor noted a state `found` holds within
/// `within`, looking every 50 ms.
async fn until(queue: &MergeQueue, within: Duration, found: impl Fn(&ClaimState) -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + within;
    while tokio::time::Instant::now() < deadline {
        if queue.claim_note().is_some_and(|note| found(&note.state)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}
