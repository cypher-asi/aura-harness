//! A run's steps as the queue saves them: merging, then the checks, a
//! step a check names itself (`queue-check: stage: postgres`) read from
//! its log while it runs, then landing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::Stage;
use support::*;

#[tokio::test]
async fn a_run_keeps_its_steps_in_order_with_the_one_its_check_named() {
    if !has_git() {
        return;
    }
    let world = world();
    let config = QueueConfig {
        test: Some("echo 'queue-check: stage: postgres'; sleep 2".to_string()),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let request = agent_pushes(&world, "aura/steps-rus276", "a.txt", "a\n");
    queue.enqueue(request).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(done.stage, None);
    let steps: Vec<Stage> = done.stages.iter().map(|time| time.stage).collect();
    assert_eq!(
        steps,
        [
            Stage::Merging,
            Stage::Testing,
            Stage::Postgres,
            Stage::Landing
        ]
    );
    let postgres = done
        .stages
        .iter()
        .find(|time| time.stage == Stage::Postgres);
    assert!(
        postgres.is_some_and(|time| time.secs >= 1),
        "{:?}",
        done.stages
    );
}
