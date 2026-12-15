//! Main moving under a run, by a push the queue didn't make: the run is
//! built and tested again on the new main and lands, whether it is a
//! batch or one entry, with or without the landing lease. No entry fails
//! or is charged, the lease stays held, and an entry the push brought in
//! is settled. A main that moves under every try only puts the entry
//! back, until that has gone on for runs on end.
//!
//! The push is made by the test check itself, so it lands between the
//! fetch and the landing every time: nothing here waits or races.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::outside_pushes::{
    batches_of_four, by_name, counting_test, enqueue_all, merge_locally, on_main, run_all,
    test_runs,
};
use crate::support::*;
use aura_exec_merge_queue::lease::{LeaseTimes, Ownership, RemoteLease};
use aura_exec_merge_queue::Integrator;

/// A clone of origin with one commit on top of main, not pushed yet.
/// Returns the clone and the commit.
fn outsider(world: &World) -> (std::path::PathBuf, String) {
    let clone = world.root.path().join("outsider");
    let (origin, to) = (world.origin.to_str().unwrap(), clone.to_str().unwrap());
    git(world.root.path(), &["clone", "-q", origin, to]);
    git(&clone, &["config", "user.name", "o"]);
    git(&clone, &["config", "user.email", "o@o"]);
    let sha = commit(&clone, "outside.txt", "pushed by hand\n");
    (clone, sha)
}

/// A check that runs `push` the first time it runs, then counts its run.
fn pushing_once(world: &World, push: &str) -> String {
    let mark = world.root.path().join("pushed.mark");
    format!(
        "if [ ! -f \"{mark}\" ]; then touch \"{mark}\"; {push}; fi; {}",
        counting_test(world),
        mark = mark.display()
    )
}

/// The outsider's push of its commit to origin's main.
fn outsider_push(clone: &Path) -> String {
    format!("git -C \"{}\" push -q origin HEAD:main", clone.display())
}

#[tokio::test]
async fn a_batch_whose_main_moved_is_tested_again_on_the_new_main_and_lands() {
    if !has_git() {
        return;
    }
    let world = world();
    let (clone, outside) = outsider(&world);
    let config = QueueConfig {
        test: Some(pushing_once(&world, &outsider_push(&clone))),
        ..batches_of_four(&world)
    };
    let (queue, processor) = queue(&world, config).await;
    enqueue_all(&world, &queue, &["a", "b", "c"]).await;

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 3, "one step lands the whole batch");
    assert_eq!(test_runs(&world), 2, "tested again on the new main");
    assert!(on_main(&world, &outside));
    for entry in queue.entries().await {
        assert_eq!(entry.status, MergeStatus::Merged, "{}", entry.branch);
        assert_eq!(entry.attempts, 1);
        assert!(on_main(&world, &entry.head));
    }
}

#[tokio::test]
async fn a_run_whose_main_moved_keeps_the_landing_lease_and_lands() {
    if !has_git() {
        return;
    }
    let world = world();
    let (clone, outside) = outsider(&world);
    let config = QueueConfig {
        test: Some(pushing_once(&world, &outsider_push(&clone))),
        ..batches_of_four(&world)
    };
    let repo = repo(&world).await;
    let times = LeaseTimes::default();
    let lease = Arc::new(RemoteLease::new(
        repo.top.clone(),
        "origin",
        "runner:r1",
        times,
    ));
    let integrator =
        Arc::new(GitIntegrator::new(repo.clone(), config).with_lease(Arc::clone(&lease)));
    assert_eq!(integrator.own_landing().await, Ownership::Owned);
    let queue = MergeQueue::open(repo, integrator, Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    enqueue_all(&world, &queue, &["a", "b"]).await;

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 2);
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
    assert!(on_main(&world, &outside));
    assert!(lease.holds().await, "a moved main is not a lost lease");
    assert_eq!(lease.claim().await, Ownership::Owned);
    assert_eq!(test_runs(&world), 2);
}

#[tokio::test]
async fn a_push_that_brings_in_an_entry_of_the_running_batch_settles_it() {
    if !has_git() {
        return;
    }
    let world = world();
    // While the batch is tested, someone pushes main with b merged into
    // it, and b's branch goes.
    let push = format!(
        "git -C \"{}\" push -q origin hand:main :refs/heads/aura/b",
        world.agent.display()
    );
    let config = QueueConfig {
        test: Some(pushing_once(&world, &push)),
        ..batches_of_four(&world)
    };
    let (queue, processor) = queue(&world, config).await;
    enqueue_all(&world, &queue, &["a", "b", "c"]).await;
    merge_locally(&world, "aura/b");

    let settled = processor.process_step().await.unwrap().unwrap();
    assert_eq!(settled.len(), 1, "the retry finds b on main");
    run_all(&processor).await;

    let entries = queue.entries().await;
    let brought = by_name(&entries, "b");
    assert_eq!(brought.status, MergeStatus::Merged);
    let detail = brought.detail.as_deref().unwrap();
    assert!(detail.contains("landed outside the queue"), "{detail}");
    for name in ["a", "c"] {
        let entry = by_name(&entries, name);
        assert_eq!(entry.status, MergeStatus::Merged, "{name}");
        assert_eq!(entry.attempts, 1, "{name}");
        assert!(entry.detail.as_deref().unwrap().contains("batch of 2"));
    }
    assert_eq!(test_runs(&world), 2, "the batch of three, then of two");
}

#[tokio::test]
async fn an_entry_alone_whose_main_moved_is_tested_again_and_lands() {
    if !has_git() {
        return;
    }
    let world = world();
    let (clone, outside) = outsider(&world);
    let config = QueueConfig {
        test: Some(pushing_once(&world, &outsider_push(&clone))),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    enqueue_all(&world, &queue, &["a"]).await;

    run_all(&processor).await;

    let entries = queue.entries().await;
    let entry = by_name(&entries, "a");
    assert_eq!(entry.status, MergeStatus::Merged);
    assert_eq!(entry.attempts, 1);
    assert!(on_main(&world, &outside) && on_main(&world, &entry.head));
    assert_eq!(test_runs(&world), 2);
}

#[tokio::test]
async fn a_main_that_moves_under_every_try_puts_the_entry_back_unblamed() {
    if !has_git() {
        return;
    }
    let world = world();
    let (clone, _) = outsider(&world);
    // Every run of the check pushes another commit to main.
    let push = format!(
        "{}; git -C \"{clone}\" commit -q --allow-empty -m again",
        outsider_push(&clone),
        clone = clone.display()
    );
    let config = QueueConfig {
        test: Some(format!("{push}; {}", counting_test(&world))),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    enqueue_all(&world, &queue, &["a"]).await;

    let back = processor.process_step().await.unwrap().unwrap();

    assert_eq!(back.len(), 1);
    let entries = queue.entries().await;
    let entry = by_name(&entries, "a");
    assert_eq!(entry.status, MergeStatus::Queued, "not failed");
    assert_eq!(entry.attempts, 0, "and not charged");
    assert!(entry.failure.is_none());
    let detail = entry.detail.as_deref().unwrap();
    assert!(detail.contains("moved under each of 3 tries"), "{detail}");

    // The safety net: it runs again at once, and only after three such
    // runs in a row does the queue stop and say why.
    processor.process_step().await.unwrap().unwrap();
    assert_eq!(queue.entries().await[0].status, MergeStatus::Queued);
    processor.process_step().await.unwrap().unwrap();
    let entries = queue.entries().await;
    let entry = by_name(&entries, "a");
    assert_eq!(entry.status, MergeStatus::Failed);
    let reason = &entry.failure.as_ref().unwrap().reason;
    assert!(reason.contains("pushes from outside the queue"), "{reason}");
    assert_eq!(test_runs(&world), 9);
}
