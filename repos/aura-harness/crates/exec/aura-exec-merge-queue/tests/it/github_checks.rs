//! Offline GitHub landing decisions against a bare origin.

#![allow(clippy::unwrap_used)]

use crate::support::{forge::FakeForge, *};
use aura_exec_merge_queue::forge::{CheckState, PrState, RevisionChecks};
use aura_exec_merge_queue::FailureKind;
use std::time::Duration;

/// An early green snapshot is not final: another job can still register.
#[tokio::test]
async fn a_late_failing_revision_check_leaves_main_untouched() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) = queue_with_check_grace(
        &world,
        QueueConfig::unchecked("main"),
        Arc::clone(&forge),
        Duration::from_millis(1),
    )
    .await;
    let main_before = origin_main(&world);
    let branch = "aura/a-rus1";
    let request = agent_pushes(&world, branch, "a.txt", "a\n");
    let head = request.push.head.clone();
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(
        number,
        &head,
        [
            RevisionChecks::Passed,
            RevisionChecks::Failed("external-lint".into()),
        ],
    );
    queue.enqueue(request).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    let failure = done.failure.unwrap();
    assert_eq!(failure.kind, FailureKind::Check);
    assert_eq!(failure.pr.map(|pr| pr.number), Some(number));
    assert_eq!(forge.status_of(&head), Some(CheckState::Failure));
    assert_eq!(origin_main(&world), main_before);
    assert_eq!(forge.pr_of(branch).state, PrState::Open);
    assert_eq!(forge.tip(branch).as_ref(), Some(&head));
    assert!(forge
        .comments_on(number)
        .iter()
        .any(|text| text.contains("external-lint")));
}

#[tokio::test]
async fn a_late_registering_revision_check_is_polled_until_it_passes() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) = queue_with_check_grace(
        &world,
        QueueConfig::unchecked("main"),
        Arc::clone(&forge),
        Duration::from_millis(1),
    )
    .await;
    let main_before = origin_main(&world);
    let branch = "aura/a-rus1";
    let request = agent_pushes(&world, branch, "a.txt", "a\n");
    let head = request.push.head.clone();
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(
        number,
        &head,
        [
            RevisionChecks::Empty,
            RevisionChecks::Pending("external-lint".into()),
            RevisionChecks::Registering,
            RevisionChecks::Empty,
            RevisionChecks::Empty,
            RevisionChecks::Passed,
        ],
    );
    queue.enqueue(request).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    // Once pending CI was observed, even settled empty reads after a
    // test-merge refresh must not authorize landing.
    let reads = forge.check_reads.lock().unwrap();
    assert!(reads.len() >= 6, "landed before CI finished: {reads:?}");
    assert!(reads.iter().all(|(pr, sha)| *pr == number && sha == &head));
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let main = origin_main(&world);
    assert_eq!(done.merged.as_ref(), Some(&main));
    assert_eq!(git(&world.origin, &["rev-parse", "main^1"]), main_before);
    assert_eq!(git(&world.origin, &["rev-parse", "main^2"]), head);
    assert_eq!(forge.pr_of(branch).state, PrState::Merged);
}

#[tokio::test]
async fn a_repo_without_checks_can_land_after_github_prepares_the_revision() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) = queue_with_check_grace(
        &world,
        QueueConfig::unchecked("main"),
        forge.clone(),
        Duration::from_millis(1),
    )
    .await;
    let branch = "aura/a-rus1";
    let request = agent_pushes(&world, branch, "a.txt", "a\n");
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(
        number,
        &request.push.head,
        [RevisionChecks::Registering, RevisionChecks::Empty],
    );
    queue.enqueue(request).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert!(forge.check_reads.lock().unwrap().len() >= 3);
}

#[tokio::test]
async fn a_red_second_member_never_reaches_main_in_a_green_batch() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let config = QueueConfig {
        batch: 2,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, forge.clone()).await;
    let first = agent_pushes(&world, "aura/a-rus1", "a.txt", "a\n");
    let branch = "aura/b-rus2";
    let second = agent_pushes(&world, branch, "b.txt", "b\n");
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(
        number,
        &second.push.head,
        [RevisionChecks::Failed("integration".into())],
    );
    queue.enqueue(first).await.unwrap();
    queue.enqueue(second).await.unwrap();
    let done = processor.process_step().await.unwrap().unwrap();
    assert_eq!(done.len(), 1, "do not push the batch");
    assert_eq!(done[0].status, MergeStatus::Merged);
    assert_eq!(forge.pr_of(branch).state, PrState::Open);
    assert_eq!(
        processor.process_next().await.unwrap().unwrap().status,
        MergeStatus::Failed
    );
}

#[tokio::test]
async fn an_unfinished_check_times_out_without_moving_main() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let config = QueueConfig {
        check_timeout: Duration::from_millis(100),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, forge.clone()).await;
    let branch = "aura/a-rus1";
    let initial = origin_main(&world);
    let request = agent_pushes(&world, branch, "a.txt", "a\n");
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(
        number,
        &request.push.head,
        [RevisionChecks::Pending("build".into())],
    );
    queue.enqueue(request).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Failed);
    assert!(done
        .failure
        .unwrap()
        .reason
        .contains("Timed out waiting for GitHub checks"));
    assert_eq!(origin_main(&world), initial);
    assert_eq!(forge.pr_of(branch).state, PrState::Open);
}

/// A GitHub check that never finishes (GitHub's `cargo test` hung for
/// hours) fails the entry with its name once past the limit, and the land
/// step said what it waited on meanwhile, rather than sitting silent
/// until the processor cut it off (r302).
#[tokio::test]
async fn a_check_pending_past_the_limit_fails_the_entry_naming_it() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let config = QueueConfig {
        github_check_limit: Duration::from_millis(50),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) =
        queue_with_check_grace(&world, config, Arc::clone(&forge), Duration::ZERO).await;
    let main_before = origin_main(&world);
    let branch = "aura/a-rus1";
    let request = agent_pushes(&world, branch, "a.txt", "a\n");
    let head = request.push.head.clone();
    let number = forge.open_by_hand(branch, "main");
    forge.script_checks(
        number,
        &head,
        [RevisionChecks::Pending("cargo test".into())],
    );
    queue.enqueue(request).await.unwrap();
    let (_, mut events) = queue.feed().subscribe();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    let failure = done.failure.unwrap();
    assert_eq!(failure.kind, FailureKind::Check);
    let named = format!("GitHub check cargo test on PR #{number} was still pending after");
    assert!(failure.reason.starts_with(&named), "{}", failure.reason);
    assert_eq!(origin_main(&world), main_before, "nothing landed");
    let mut said = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let aura_exec_merge_queue::LiveKind::Status { text } = event.kind {
            said.push(text);
        }
    }
    let waited = format!("waiting on GitHub check cargo test on PR #{number}");
    assert!(said.contains(&waited), "{said:?}");
}
