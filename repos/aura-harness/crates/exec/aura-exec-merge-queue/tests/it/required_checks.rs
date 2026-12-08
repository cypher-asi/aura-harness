//! Only the GitHub checks the target requires gate a landing: the queue
//! builds and tests the merge itself, and the commit it pushes never runs
//! GitHub's CI (`docs/merge-queue-runner.md`, "Which GitHub checks gate
//! landing").

#![allow(clippy::unwrap_used)]

use crate::support::{forge::FakeForge, *};
use aura_exec_merge_queue::forge::{CheckGate, ForgeError, PrState, RevisionChecks};
use aura_exec_merge_queue::{LiveEvent, LiveKind};
use std::collections::BTreeSet;
use std::time::Duration;

/// A queue over a fake forge, one agent's PR on it whose GitHub checks
/// read `script`, enqueued; the PR's number.
async fn queued_with_checks(
    world: &World,
    forge: &Arc<FakeForge>,
    script: Vec<RevisionChecks>,
) -> (MergeQueue, Processor, u64) {
    let (queue, processor) = queue_with_check_grace(
        world,
        QueueConfig::unchecked("main"),
        Arc::clone(forge),
        Duration::ZERO,
    )
    .await;
    let branch = "aura/a-rus1";
    let request = agent_pushes(world, branch, "a.txt", "a\n");
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(number, &request.push.head, script);
    queue.enqueue(request).await.unwrap();
    (queue, processor, number)
}

fn statuses(events: &mut tokio::sync::broadcast::Receiver<LiveEvent>) -> Vec<String> {
    let mut said = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let LiveKind::Status { text } = event.kind {
            said.push(text);
        }
    }
    said
}

#[tokio::test]
async fn a_required_check_is_waited_for_until_it_passes() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    forge.required.answer(Ok(&["cargo test"]));
    let script = vec![
        RevisionChecks::Pending("cargo test".into()),
        RevisionChecks::Passed,
    ];
    let (_queue, processor, number) = queued_with_checks(&world, &forge, script).await;

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let required = CheckGate::Required(BTreeSet::from(["cargo test".to_string()]));
    let gates = forge.required.gates.lock().unwrap().clone();
    assert!(gates.len() >= 2, "read until it passed: {gates:?}");
    assert!(gates.iter().all(|gate| *gate == required), "{gates:?}");
    assert_eq!(forge.pr_of("aura/a-rus1").state, PrState::Merged);
    assert!(forge
        .check_reads
        .lock()
        .unwrap()
        .iter()
        .all(|(n, _)| *n == number));
}

/// #889: GitHub's `cargo test` hung, but main requires no check, so the
/// queue's own tested merge lands without reading GitHub's checks.
#[tokio::test]
async fn no_required_check_lands_without_waiting_on_a_hung_one() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    forge.required.answer(Ok(&["aura/merge-queue"]));
    let script = vec![RevisionChecks::Pending("cargo test".into())];
    let (_queue, processor, _) = queued_with_checks(&world, &forge, script).await;

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(*forge.required.reads.lock().unwrap(), 1);
    assert!(
        forge.check_reads.lock().unwrap().is_empty(),
        "no check read"
    );
    assert_eq!(forge.pr_of("aura/a-rus1").state, PrState::Merged);
}

/// A failed read of main's protection waits for every check, as before,
/// and the run's status says so.
#[tokio::test]
async fn a_failed_lookup_waits_for_every_check_and_says_so() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let refused = ForgeError::Failed("Resource not accessible by integration".into());
    forge.required.answer(Err(refused));
    let script = vec![
        RevisionChecks::Pending("cargo test".into()),
        RevisionChecks::Passed,
    ];
    let (queue, processor, number) = queued_with_checks(&world, &forge, script).await;
    let (_, mut events) = queue.feed().subscribe();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let gates = forge.required.gates.lock().unwrap().clone();
    assert!(!gates.is_empty());
    assert!(
        gates.iter().all(|gate| *gate == CheckGate::All),
        "{gates:?}"
    );
    let said = statuses(&mut events);
    let note = "every check: main's required checks could not be read";
    assert!(said.contains(&format!("waiting on {note}")), "{said:?}");
    let waited = format!("waiting on GitHub check cargo test on PR #{number} ({note})");
    assert!(said.contains(&waited), "{said:?}");
}
