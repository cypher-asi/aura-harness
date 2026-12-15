//! GitHub showing a PR a few seconds out of date: a batch that passed
//! its checks still lands, and a single entry lands without being
//! checked twice. The queue pushes nothing to a PR's branch, so a stale
//! read still shows the head that was tested.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::forge::PrState;
use std::sync::atomic::Ordering;
use support::forge::FakeForge;
use support::*;

/// A test check that records each commit it ran on.
fn recording_test(world: &World) -> String {
    let log = world.root.path().join("tested.log");
    format!("git rev-parse HEAD >> \"{}\"", log.display())
}

fn test_runs(world: &World) -> usize {
    let log = world.root.path().join("tested.log");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .count()
}

#[tokio::test]
async fn a_passed_batch_lands_though_github_shows_the_pushes_late() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, Arc::clone(&forge)).await;
    let branches = ["aura/a-rus1", "aura/b-rus2"];
    for (branch, file) in branches.iter().zip(["a.txt", "b.txt"]) {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }
    // The first reads after the queue's pushes still show the old heads.
    forge.stale_reads.store(2, Ordering::SeqCst);

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 2, "the batch landed");
    assert!(
        finished.iter().all(|e| e.status == MergeStatus::Merged),
        "{finished:?}"
    );
    assert_eq!(test_runs(&world), 1, "one test run, for the batch");
    assert_eq!(
        finished[1].merged.as_deref(),
        Some(origin_main(&world).as_str())
    );
    for branch in branches {
        assert_eq!(forge.pr_of(branch).state, PrState::Merged, "{branch}");
    }
}

#[tokio::test]
async fn a_single_entry_lands_once_checked_though_github_shows_the_push_late() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, Arc::clone(&forge)).await;
    queue
        .enqueue(agent_pushes(&world, "aura/a-rus1", "a.txt", "x\n"))
        .await
        .unwrap();
    forge.stale_reads.store(1, Ordering::SeqCst);

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(test_runs(&world), 1, "checked once, not again");
    assert_eq!(done.merged.as_deref(), Some(origin_main(&world).as_str()));
    assert_eq!(forge.pr_of("aura/a-rus1").state, PrState::Merged);
}
