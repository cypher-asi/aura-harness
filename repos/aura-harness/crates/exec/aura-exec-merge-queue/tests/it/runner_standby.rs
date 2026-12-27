//! Managed handoff and rollback on a disposable bare origin.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::lease::{clock, lease_on_origin, second_clone, TIMES};
use crate::runner::{main_tests_with, spec, wait_for};
use crate::support::*;
use aura_exec_merge_queue::lease::{Fenced, Ownership, RemoteLease, LEASE_REF};
use aura_exec_merge_queue::runner::QueueRunner;
use aura_exec_merge_queue::ClaimState;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

const NEXT: &str = "runner:test";

async fn waiting(runner: &QueueRunner) {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(note) = runner.queue().claim_note() {
                match note.state {
                    ClaimState::Standby | ClaimState::LeaseHeld { .. } => break,
                    ClaimState::LeaseUnknown { error } => panic!("{error}"),
                    _ => {}
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("processor never waited for a transfer");
    assert_eq!(runner.confirmed_lease().await.unwrap(), None);
}

#[tokio::test]
async fn transfer_requires_the_exact_live_local_lease_and_a_distinct_runner() {
    assert!(has_git());
    let world = world();
    let offset = Arc::new(AtomicI64::new(0));
    let old = RemoteLease::new(world.hub.clone(), "origin", "runner:old", TIMES)
        .with_clock(clock(&offset));
    let other = RemoteLease::new(second_clone(&world, "other"), "origin", old.owner(), TIMES);
    assert_eq!(old.claim().await, Ownership::Owned);
    let original = lease_on_origin(&world);
    assert!(other.transfer_to(1, NEXT).await.is_err());
    for invalid in [old.owner(), "runner:", "runner:  ", "hub:other", "next"] {
        assert!(old.transfer_to(1, invalid).await.is_err());
    }
    assert!(old.transfer_to(2, NEXT).await.is_err());
    assert!(old.transfer_to(u64::MAX, NEXT).await.is_err());
    offset.store(11, Ordering::SeqCst);
    assert!(old.transfer_to(1, NEXT).await.is_err());
    assert_eq!(lease_on_origin(&world), original);

    // Same live owner and epoch, but another process renewed the ref.
    offset.store(0, Ordering::SeqCst);
    assert_eq!(other.claim().await, Ownership::Owned);
    let renewed = lease_on_origin(&world);
    assert!(old.transfer_to(1, NEXT).await.is_err());
    assert!(!old.holds().await);
    assert_eq!(lease_on_origin(&world), renewed);
}

#[tokio::test]
async fn standby_only_lands_once_after_direct_transfer() {
    assert!(has_git());
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let before = origin_main(&world);
    let old = RemoteLease::new(
        second_clone(&world, "incumbent"),
        "origin",
        "hub:old",
        TIMES,
    );
    assert_eq!(old.claim().await, Ownership::Owned);
    let runner = QueueRunner::standby(spec(&world), None, TIMES, 2)
        .await
        .unwrap();
    let entry = agent_pushes(&world, "aura/a", "a.txt", "a\n");
    let head = entry.push.head.clone();
    runner.enqueue(entry).await.unwrap();
    waiting(&runner).await;
    assert_eq!(origin_main(&world), before);
    assert_eq!(lease_on_origin(&world).owner, old.owner());

    let sent = old.transfer_to(1, NEXT).await.unwrap();
    assert_eq!((sent.owner.as_str(), sent.epoch), (NEXT, 2));
    assert!(!old.holds().await);
    assert_eq!(
        git(&world.origin, &["reflog", "show", "--format=%H", LEASE_REF])
            .lines()
            .count(),
        2
    );
    assert_eq!(
        old.push_fenced(&head, "refs/heads/main").await.unwrap(),
        Fenced::NotOwner
    );
    runner.wake_for_transfer(sent.epoch).await;
    assert_eq!(
        runner.confirmed_lease().await.unwrap().unwrap().epoch,
        sent.epoch
    );
    assert_eq!(wait_for(&runner, "aura/a", MergeStatus::Merged).await, 1);
    runner.stop().await;
    let confirmed = runner.confirmed_lease().await.unwrap().unwrap();
    assert_eq!(confirmed, lease_on_origin(&world));
    assert_eq!(confirmed.epoch, sent.epoch);
    assert!(confirmed.expires_at > sent.expires_at);
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    assert_eq!(moves.lines().take_while(|sha| *sha != before).count(), 1);
    assert_ne!(origin_main(&world), before);
}

#[cfg(unix)]
#[tokio::test]
async fn the_managed_runner_fences_staging_and_branch_deletion_too() {
    assert!(has_git());
    let world = world();
    let entry = agent_pushes(&world, "aura/a", "a.txt", "a\n");
    let forge = Arc::new(forge::FakeForge::new(world.origin.clone()));
    forge.required.answer(Ok(&["aura/merge-queue"]));
    // Reject every push that doesn't update the lease in the same transaction.
    aura_core_types::test_support::write_executable(
        &world.origin.join("hooks/pre-receive"),
        "#!/bin/sh\nwhile read old new ref; do\n  if [ \"$ref\" = refs/aura-queue/lease ]; then fenced=yes; fi\ndone\ntest \"$fenced\" = yes\n",
    )
    .unwrap();
    let old = RemoteLease::new(second_clone(&world, "old"), "origin", "hub:old", TIMES);
    assert_eq!(old.claim().await, Ownership::Owned);
    old.transfer_to(1, NEXT).await.unwrap();
    let runner = QueueRunner::standby(spec(&world), Some(forge.clone()), TIMES, 2)
        .await
        .unwrap();
    runner.enqueue(entry).await.unwrap();
    wait_for(&runner, "aura/a", MergeStatus::Merged).await;
    runner.stop().await;
    assert_eq!(
        forge.tip("aura-merge-queue/main"),
        Some(origin_main(&world))
    );
    assert_eq!(forge.tip("aura/a"), None);
    assert_eq!(runner.confirmed_lease().await.unwrap().unwrap().epoch, 2);
}

#[tokio::test]
async fn restart_never_takes_an_absent_or_expired_lease_or_releases_a_different_epoch() {
    assert!(has_git());
    let world = world();
    let runner = QueueRunner::standby(spec(&world), None, TIMES, 2)
        .await
        .unwrap();
    waiting(&runner).await;
    let offset = Arc::new(AtomicI64::new(-11));
    let old = RemoteLease::new(second_clone(&world, "old"), "origin", "hub:old", TIMES)
        .with_clock(clock(&offset));
    assert_eq!(old.peek().await.unwrap(), None);
    assert_eq!(old.claim().await, Ownership::Owned);
    let expired = old.transfer_to(1, NEXT).await.unwrap();
    let runner = runner.restart().await.unwrap();
    waiting(&runner).await;
    assert_eq!(lease_on_origin(&world), expired, "expired within skew");

    offset.store(2, Ordering::SeqCst);
    assert_eq!(old.claim().await, Ownership::Owned);
    let newer = old.transfer_to(3, NEXT).await.unwrap();
    let runner = runner.restart().await.unwrap();
    waiting(&runner).await;
    runner.release().await.unwrap();
    assert_eq!(lease_on_origin(&world), newer);
}

#[tokio::test]
async fn rollback_fences_an_in_flight_landing_and_the_restarted_runner() {
    assert!(has_git());
    let world = world();
    let started = world.root.path().join("started");
    let go = world.root.path().join("go");
    main_tests_with(
        &world,
        &format!(
            "touch \"{}\"; while [ ! -f \"{}\" ]; do sleep 0.05; done",
            started.display(),
            go.display()
        ),
    );
    let before = origin_main(&world);
    let offset = Arc::new(AtomicI64::new(0));
    let old = RemoteLease::new(second_clone(&world, "old"), "origin", "hub:old", TIMES)
        .with_clock(clock(&offset));
    assert_eq!(old.claim().await, Ownership::Owned);
    old.transfer_to(1, NEXT).await.unwrap();
    let runner = QueueRunner::standby(spec(&world), None, TIMES, 2)
        .await
        .unwrap();
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while !started.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(runner.confirmed_lease().await.unwrap().unwrap().epoch, 2);

    // By the hub's clock the runner is gone; roll back while the runner
    // still believes it holds a live lease and is about to push.
    offset.store(13, Ordering::SeqCst);
    assert_eq!(old.claim().await, Ownership::Owned);
    let rolled_back = lease_on_origin(&world);
    assert_eq!(rolled_back.epoch, 3);
    assert_eq!(runner.confirmed_lease().await.unwrap(), None);
    std::fs::write(go, "").unwrap();
    waiting(&runner).await;
    assert_eq!(wait_for(&runner, "aura/a", MergeStatus::Queued).await, 0);
    old.release().await.unwrap();
    let released = lease_on_origin(&world);
    let runner = runner.restart().await.unwrap();
    waiting(&runner).await;
    runner.release().await.unwrap();
    assert_eq!(lease_on_origin(&world), released);
    assert_eq!(origin_main(&world), before);
}

#[cfg(unix)]
#[tokio::test]
async fn a_lost_push_reply_is_not_a_successful_transfer() {
    assert!(has_git());
    let world = world();
    let old = RemoteLease::new(world.hub.clone(), "origin", "hub:old", TIMES);
    assert_eq!(old.claim().await, Ownership::Owned);
    // Accept the update at the bare repo, but fail the transport.
    let receive = world.root.path().join("lost-reply");
    aura_core_types::test_support::write_executable(
        &receive,
        "#!/bin/sh\ngit receive-pack \"$@\"\nexit 1\n",
    )
    .unwrap();
    git(
        &world.hub,
        &[
            "config",
            "remote.origin.receivepack",
            receive.to_str().unwrap(),
        ],
    );
    assert!(old.transfer_to(1, NEXT).await.is_err());
    assert!(!old.holds().await);
    assert_eq!(lease_on_origin(&world).owner, NEXT);
    assert!(old.transfer_to(1, NEXT).await.is_err());
}
