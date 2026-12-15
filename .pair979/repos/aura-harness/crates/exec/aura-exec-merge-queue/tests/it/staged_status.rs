//! A target whose ruleset requires the queue's status
//! (`aura/merge-queue`) takes a push only of a commit carrying it, and
//! GitHub takes a status only on a commit it has: the queue stages its
//! tested merge on `aura-merge-queue/<target>`, sets the status, then
//! pushes the target (`integrate/stage.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::{forge::FakeForge, *};
use aura_exec_merge_queue::forge::{CheckState, PrState};
use aura_exec_merge_queue::{HoldKind, QueueEvent};
use std::sync::atomic::Ordering;

const STAGING: &str = "aura-merge-queue/main";

/// A fake forge over `world` whose main requires the queue's status, and
/// which takes a status only on a commit origin has.
fn requiring_forge(world: &World) -> Arc<FakeForge> {
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    forge.required.answer(Ok(&["aura/merge-queue"]));
    forge.status_rules.strict.store(true, Ordering::SeqCst);
    forge
}

#[tokio::test]
async fn a_required_status_is_set_on_the_staged_merge_before_main_moves() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = requiring_forge(&world);
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let before = origin_main(&world);
    queue
        .enqueue(agent_pushes(&world, "aura/a-rus1", "a.txt", "a\n"))
        .await
        .unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let landed = origin_main(&world);
    assert_ne!(landed, before);
    assert_eq!(done.merged.as_deref(), Some(landed.as_str()));
    assert_eq!(forge.status_of(&landed), Some(CheckState::Success));
    // When its status was set, the merge was staged and main not yet moved.
    let then = forge.status_rules.branches_when(&landed).expect("set");
    assert_eq!(then.get(STAGING), Some(&landed), "staged first");
    assert_eq!(then.get("main"), Some(&before), "main moved after");
    // The staging branch stays for the next landing to force-update.
    assert_eq!(forge.tip(STAGING).as_deref(), Some(landed.as_str()));
    assert_eq!(forge.pr_of("aura/a-rus1").state, PrState::Merged);
}

#[tokio::test]
async fn a_status_main_doesnt_require_stages_nothing() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    forge.required.answer(Ok(&["cargo test"]));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    queue
        .enqueue(agent_pushes(&world, "aura/a-rus1", "a.txt", "a\n"))
        .await
        .unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(forge.tip(STAGING), None, "no staging push");
    let landed = origin_main(&world);
    let then = forge.status_rules.branches_when(&landed).expect("set");
    assert!(!then.contains_key(STAGING));
}

#[tokio::test]
async fn a_required_status_that_cant_be_set_lands_nothing_and_holds() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = requiring_forge(&world);
    forge.status_rules.refused.store(true, Ordering::SeqCst);
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let before = origin_main(&world);
    queue
        .enqueue(agent_pushes(&world, "aura/a-rus1", "a.txt", "a\n"))
        .await
        .unwrap();
    let mut events = queue.subscribe();

    let back = processor.process_next().await.unwrap().unwrap();

    assert_eq!(back.status, MergeStatus::Queued, "{:?}", back.detail);
    assert!(back.failure.is_none(), "not the entry's fault");
    assert_eq!(origin_main(&world), before, "nothing landed");
    assert_eq!(forge.pr_of("aura/a-rus1").state, PrState::Open);
    let mut held = None;
    while let Ok(event) = events.try_recv() {
        if let QueueEvent::Held { hold, .. } = event {
            held = Some(hold);
        }
    }
    let hold = held.expect("the queue holds");
    assert_eq!(hold.kind, HoldKind::ForgeUnavailable);
    assert!(
        hold.reason
            .contains("aura/merge-queue, which main requires, could not be posted"),
        "{}",
        hold.reason
    );
    assert!(
        hold.reason.contains("Commit statuses (write)"),
        "{}",
        hold.reason
    );
}

#[tokio::test]
async fn a_batch_stages_its_tip_before_its_required_status() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = requiring_forge(&world);
    let config = QueueConfig {
        test: Some("true".to_string()),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, Arc::clone(&forge)).await;
    let before = origin_main(&world);
    let branches = ["aura/a-rus1", "aura/b-rus2", "aura/c-rus3"];
    for (branch, file) in branches.iter().zip(["a.txt", "b.txt", "c.txt"]) {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 3);
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
    let tip = origin_main(&world);
    assert_eq!(finished[2].merged.as_deref(), Some(tip.as_str()));
    let then = forge.status_rules.branches_when(&tip).expect("set");
    assert_eq!(
        then.get(STAGING),
        Some(&tip),
        "the batch's tip staged first"
    );
    assert_eq!(then.get("main"), Some(&before), "main moved after");
    for entry in &finished {
        let link = entry.merged.clone().unwrap();
        assert_eq!(forge.status_of(&link), Some(CheckState::Success));
    }
}
