//! A hold made by hand under a cloud runner lasts until someone resumes
//! it: the hub's queue keeps it, and the runner is made to follow, after
//! the hub held the lease and on a runner that starts on a new machine.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner_link::{hub, land_here_by_hand, relink, runner_spec, start_runner, Remote};
use crate::support::*;
use aura_exec_merge_queue::lease::LeaseTimes;
use aura_exec_merge_queue::runner::{LinkState, QueueRunner, RunnerSpec};
use aura_exec_merge_queue::QueueAction;
use std::sync::atomic::{AtomicBool, Ordering};

fn hold() -> QueueAction {
    QueueAction::Hold {
        reason: "main is being fixed".to_string(),
    }
}

/// Who holds `runner`'s queue by hand, and why.
async fn held_by(runner: &QueueRunner) -> Option<(String, String)> {
    let paused = runner.page(0).await.paused?;
    Some((paused.by, paused.reason))
}

fn coo2() -> (String, String) {
    ("COO2".to_string(), "main is being fixed".to_string())
}

fn remote_to(runner: &Arc<QueueRunner>) -> Arc<Remote> {
    Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(runner)),
        down: AtomicBool::new(false),
    })
}

#[tokio::test]
async fn a_hold_made_while_the_hub_lands_reaches_the_runner_at_hand_back() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = remote_to(&runner);
    let hub = hub(&world, Arc::clone(&remote)).await;
    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    crate::runner_link::runner_merged(&runner, "aura/a").await;
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    land_here_by_hand(&world, &hub, &remote, &runner).await;

    // The hub holds the lease: the hold is made on its queue alone.
    hub.link.act(hold(), "COO2").await.unwrap().unwrap();

    // The runner comes back, its queue as it was before the hold.
    let back = start_runner(&world).await;
    assert_eq!(held_by(&back).await, None);
    *remote.runner.write().await = Arc::clone(&back);
    remote.down.store(false, Ordering::SeqCst);
    let link = relink(&hub, Arc::clone(&remote));
    assert_eq!(link.sync(10).await, LinkState::Runner);
    assert!(!hub.lease.holds().await, "the lease went back");

    assert_eq!(held_by(&back).await, Some(coo2()), "the runner holds too");
    let on_hub = hub.queue.page(0).await.paused.map(|p| (p.by, p.reason));
    assert_eq!(on_hub, Some(coo2()), "the hub still holds");
    back.stop().await;
}

#[tokio::test]
async fn a_runner_on_a_new_machine_takes_the_hubs_hold_until_it_is_resumed() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = remote_to(&runner);
    let hub = hub(&world, Arc::clone(&remote)).await;
    hub.link.act(hold(), "COO2").await.unwrap().unwrap();
    assert_eq!(held_by(&runner).await, Some(coo2()));
    runner.release().await.unwrap();

    // A new machine: a clone of its own, so a queue file of its own.
    let fresh = world.root.path().join("runner2");
    git(
        world.root.path(),
        &[
            "clone",
            "-q",
            world.origin.to_str().unwrap(),
            fresh.to_str().unwrap(),
        ],
    );
    let spec = RunnerSpec {
        repo: fresh,
        work: world.root.path().join("runner2-work"),
        owner: "runner:r2".to_string(),
        ..runner_spec(&world)
    };
    let new = Arc::new(
        QueueRunner::start(spec, None, LeaseTimes::default())
            .await
            .unwrap(),
    );
    assert_eq!(held_by(&new).await, None, "it starts with no hold");
    *remote.runner.write().await = Arc::clone(&new);

    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    assert_eq!(held_by(&new).await, Some(coo2()), "the first poll holds it");
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    assert_eq!(held_by(&new).await, Some(coo2()), "and the next keeps it");

    hub.link
        .act(QueueAction::Resume, "user")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(held_by(&new).await, None);
    assert!(hub.queue.page(0).await.paused.is_none());
    new.stop().await;
}

#[tokio::test]
async fn a_resume_while_the_runner_is_out_of_reach_reaches_it_when_it_answers() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = remote_to(&runner);
    let hub = hub(&world, Arc::clone(&remote)).await;
    hub.link.act(hold(), "COO2").await.unwrap().unwrap();

    remote.down.store(true, Ordering::SeqCst);
    let resumed = hub.link.act(QueueAction::Resume, "user").await.unwrap();
    assert!(
        resumed.is_ok(),
        "the hub's queue keeps the hold: {resumed:?}"
    );
    assert!(hub.queue.page(0).await.paused.is_none());
    assert_eq!(held_by(&runner).await, Some(coo2()), "not told yet");

    remote.down.store(false, Ordering::SeqCst);
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    assert_eq!(held_by(&runner).await, None, "resumed on its next poll");
    runner.stop().await;
}

#[tokio::test]
async fn follower_recovers_a_push_and_observes_the_incumbent_pause_without_changing_it() {
    use aura_exec_merge_queue::runner::{ActRequest, RunnerApi};
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = remote_to(&runner);
    let hub = hub(&world, Arc::clone(&remote)).await;
    let desktop = |action| ActRequest {
        action,
        by: "COO2".into(),
        entry: None,
    };
    runner.act(&desktop(hold())).await.unwrap().unwrap();
    remote.down.store(true, Ordering::SeqCst);
    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    assert!(matches!(
        hub.link.poll_follower(10).await.state,
        LinkState::Unreachable { .. }
    ));
    assert!(!hub.gate.load(Ordering::SeqCst));
    remote.down.store(false, Ordering::SeqCst);
    for _ in 0..2 {
        assert_eq!(hub.link.poll_follower(10).await.state, LinkState::Runner);
        assert_eq!(held_by(&runner).await, Some(coo2()));
        assert_eq!(
            hub.queue.paused().await.unwrap().map(|p| (p.by, p.reason)),
            Some(coo2())
        );
        assert!(!hub.lease.holds().await);
        assert!(!hub.gate.load(Ordering::SeqCst));
    }
    let entries = runner.page(10).await.entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries.first().unwrap().branch, "aura/a");
    runner
        .act(&desktop(QueueAction::Resume))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hub.link.poll_follower(10).await.state, LinkState::Runner);
    assert_eq!(held_by(&runner).await, None);
    assert!(hub.queue.paused().await.unwrap().is_none());
    crate::runner_link::runner_merged(&runner, "aura/a").await;
    runner.stop().await;
}
