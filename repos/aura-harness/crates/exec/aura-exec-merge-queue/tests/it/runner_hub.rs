//! The hub with its runner on: a push goes to the runner and its finish
//! comes back to the hub as the notice the agent gets; the PR scan runs
//! only where the landing lease is held, and the hub learns the agent
//! behind a PR the runner's scan queued.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner_link::{hub, runner_merged, start_runner, status_in, Hub, Remote};
use crate::support;

use aura_exec_merge_queue::lease::{LeaseTimes, Ownership, RemoteLease};
use aura_exec_merge_queue::runner::{LinkState, QueueRunner, RunnerLink};
use aura_exec_merge_queue::{Integrator, Origin, QueueEvent};
use std::sync::atomic::AtomicBool;
use support::forge::FakeForge;
use support::*;

fn remote(runner: &Arc<QueueRunner>) -> Arc<Remote> {
    Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(runner)),
        down: AtomicBool::new(false),
    })
}

/// A link from `hub` to `runner` whose registry has agent `ab12` behind
/// the agent name RUS9.
fn link_knowing_rus9(runner: &Arc<QueueRunner>, hub: &Hub) -> RunnerLink {
    RunnerLink::new(
        remote(runner),
        hub.queue.clone(),
        Arc::clone(&hub.lease),
        Arc::new(AtomicBool::new(false)),
    )
    .with_origins(Arc::new(|origin: &Origin| {
        (origin.agent_name.as_deref() == Some("RUS9")).then(|| Origin {
            agent: Some("ab12".to_string()),
            ..origin.clone()
        })
    }))
}

#[tokio::test]
async fn a_push_goes_to_the_runner_and_its_finish_reaches_the_hub_as_a_notice() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let hub = hub(&world, remote(&runner)).await;
    let mut events = hub.queue.subscribe();

    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    assert!(
        status_in(&runner.page(10).await.entries, "aura/a")
            .await
            .is_some(),
        "the push reached the runner"
    );
    runner_merged(&runner, "aura/a").await;
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);

    let mut finished = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let QueueEvent::Finished(entry) = event {
            finished.push(entry.branch.clone());
        }
    }
    assert_eq!(finished, ["aura/a"], "the agent hears its merge once");
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    assert!(
        !std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, QueueEvent::Finished(_))),
        "a mirrored finish is announced once"
    );
    assert!(!hub.lease.holds().await, "the hub never landed");
    runner.stop().await;
}

#[tokio::test]
async fn the_runner_scans_github_only_while_it_holds_the_lease() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    // Another queue of the repo holds the lease: the runner doesn't scan.
    let other = RemoteLease::new(
        world.agent.clone(),
        "origin",
        "hub:h1",
        LeaseTimes::default(),
    );
    assert_eq!(other.claim().await, Ownership::Owned);
    let runner = start_runner(&world).await;
    agent_pushes(&world, "aura/fix-rus9", "x.txt", "x\n");
    forge.open_by_hand("aura/fix-rus9", "main");
    assert!(runner.scan_once(forge.as_ref()).await.unwrap().is_none());
    assert!(runner.page(10).await.entries.is_empty());
    runner.stop().await;
    other.release().await.unwrap();

    // The lease is free: a runner that lands an entry holds it, and scans.
    let runner = start_runner(&world).await;
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    runner_merged(&runner, "aura/a").await;
    let report = runner.scan_once(forge.as_ref()).await.unwrap().unwrap();
    assert_eq!(report.queued.len(), 1);
    let page = runner.page(10).await;
    let scanned = page
        .entries
        .iter()
        .find(|e| e.branch == "aura/fix-rus9")
        .unwrap();
    assert_eq!(scanned.origin.agent_name.as_deref(), Some("RUS9"));
    assert_eq!(scanned.origin.agent, None, "the runner knows no agents");

    // The hub mirrors it with the agent its registry has for RUS9.
    let hub = hub(&world, remote(&runner)).await;
    let poll = link_knowing_rus9(&runner, &hub).poll(10).await;
    assert_eq!(poll.added.len(), 2, "both entries were new to the hub");
    let mirrored = hub.queue.entries().await;
    let scanned = mirrored
        .iter()
        .find(|e| e.branch == "aura/fix-rus9")
        .unwrap();
    assert_eq!(scanned.origin.agent.as_deref(), Some("ab12"));
    runner.stop().await;
}

#[tokio::test]
async fn stop_hands_the_queue_and_the_lease_back_and_the_hub_lands_the_rest_once() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let runner = start_runner(&world).await;
    let hub = hub(&world, remote(&runner)).await;
    let before = origin_main(&world);
    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    runner_merged(&runner, "aura/a").await;
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);

    hub.link.stop().await.unwrap();

    assert!(hub.link.is_stopped());
    assert_eq!(hub.link.sync(10).await, LinkState::Stopped, "no more polls");
    assert_eq!(
        hub.integrator.own_landing().await,
        Ownership::Owned,
        "the runner released its lease and the hub takes it at once"
    );
    // A push after the stop lands on the hub; `aura/a` is not landed again.
    hub.link
        .forward(agent_pushes(&world, "aura/b", "b.txt", "b\n"))
        .await
        .unwrap();
    while hub.processor.process_next().await.unwrap().is_some() {}
    let entries = hub.queue.entries().await;
    assert_eq!(
        status_in(&entries, "aura/a").await,
        Some(MergeStatus::Merged)
    );
    assert_eq!(
        status_in(&entries, "aura/b").await,
        Some(MergeStatus::Merged)
    );
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    assert_eq!(moves.lines().take_while(|sha| *sha != before).count(), 2);
    assert!(
        status_in(&runner.page(10).await.entries, "aura/b")
            .await
            .is_none(),
        "a stopped runner gets no pushes"
    );
}
