//! A change by hand the hub makes while its runner can't be reached (its
//! machine asleep) is kept in the hub's queue file and sent to the
//! runner on the next poll it answers, before the mirror; and a landing
//! the runner reports shows as merged on the hub whatever its copy said.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner_link::{hub, runner_merged, start_runner, status_in, Remote};
use crate::support::*;
use aura_exec_merge_queue::runner::{LinkState, QueueRunner};
use aura_exec_merge_queue::{EntryId, QueueAction, QueueEvent};
use std::sync::atomic::{AtomicBool, Ordering};

fn remote_to(runner: &Arc<QueueRunner>) -> Arc<Remote> {
    Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(runner)),
        down: AtomicBool::new(false),
    })
}

async fn id_of(queue: &MergeQueue, branch: &str) -> EntryId {
    queue
        .entries()
        .await
        .into_iter()
        .find(|entry| entry.branch == branch)
        .map(|entry| entry.id)
        .unwrap()
}

/// Each entry `events` announced finished: its branch and how.
fn finished(
    events: &mut tokio::sync::broadcast::Receiver<QueueEvent>,
) -> Vec<(String, MergeStatus)> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            QueueEvent::Finished(entry) => Some((entry.branch, entry.status)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_cancel_made_while_the_runner_slept_reaches_it_before_it_runs_the_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = remote_to(&runner);
    let hub = hub(&world, Arc::clone(&remote)).await;
    // Held, so `aura/a` waits on the runner.
    let hold = QueueAction::Hold {
        reason: "hold".to_string(),
    };
    hub.link.act(hold, "user").await.unwrap().unwrap();
    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    let id = id_of(&hub.queue, "aura/a").await;

    remote.down.store(true, Ordering::SeqCst);
    let cancel = QueueAction::Cancel { id };
    let done = hub.link.act(cancel, "COO2").await.unwrap().unwrap();
    assert!(done.said.contains("told when it answers"), "{}", done.said);
    let on_hub = hub.queue.entries().await;
    assert_eq!(
        status_in(&on_hub, "aura/a").await,
        Some(MergeStatus::Failed)
    );
    assert_eq!(hub.queue.unsent().await.unwrap().len(), 1, "in the file");
    let on_runner = runner.queue().entries().await;
    assert_eq!(
        status_in(&on_runner, "aura/a").await,
        Some(MergeStatus::Queued),
        "the runner never heard"
    );

    // It wakes: the next poll tells it, before it mirrors.
    remote.down.store(false, Ordering::SeqCst);
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);
    let on_runner = runner.queue().entries().await;
    let a = on_runner.iter().find(|e| e.branch == "aura/a").unwrap();
    assert_eq!(a.status, MergeStatus::Failed, "cancelled there too");
    assert!(a.detail.as_deref().unwrap_or_default().contains("COO2"));
    assert!(hub.queue.unsent().await.unwrap().is_empty(), "sent once");
    let on_hub = hub.queue.entries().await;
    assert_eq!(
        status_in(&on_hub, "aura/a").await,
        Some(MergeStatus::Failed)
    );
    runner.stop().await;
}

#[tokio::test]
async fn a_cancel_that_reaches_the_runner_after_it_landed_the_entry_shows_it_merged() {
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
    let id = id_of(&hub.queue, "aura/a").await;
    remote.down.store(true, Ordering::SeqCst);
    let cancel = QueueAction::Cancel { id };
    hub.link.act(cancel, "COO2").await.unwrap().unwrap();
    runner_merged(&runner, "aura/a").await;

    let mut events = hub.queue.subscribe();
    remote.down.store(false, Ordering::SeqCst);
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);

    let on_hub = hub.queue.entries().await;
    assert_eq!(
        status_in(&on_hub, "aura/a").await,
        Some(MergeStatus::Merged)
    );
    assert_eq!(
        finished(&mut events),
        [("aura/a".to_string(), MergeStatus::Merged)]
    );
    assert!(hub.queue.unsent().await.unwrap().is_empty());
    runner.stop().await;
}

#[tokio::test]
async fn a_landing_the_runner_reports_overrides_a_cancel_made_on_the_hub_alone() {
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
    // As before the fix, with no runner linked: the hub's copy alone.
    let cancel = QueueAction::Cancel {
        id: id_of(&hub.queue, "aura/a").await,
    };
    hub.queue.act(cancel, "COO2").await.unwrap().unwrap();
    runner_merged(&runner, "aura/a").await;

    let mut events = hub.queue.subscribe();
    assert_eq!(hub.link.sync(10).await, LinkState::Runner);

    let on_hub = hub.queue.entries().await;
    let a = on_hub.iter().find(|e| e.branch == "aura/a").unwrap();
    assert_eq!(a.status, MergeStatus::Merged, "it is on main");
    assert!(a.merged.is_some());
    assert_eq!(
        finished(&mut events),
        [("aura/a".to_string(), MergeStatus::Merged)]
    );
    runner.stop().await;
}
