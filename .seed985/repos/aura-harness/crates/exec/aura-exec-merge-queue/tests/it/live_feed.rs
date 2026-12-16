//! A run's live feed (`aura_exec_merge_queue::live`): a listener hears
//! each step of an entry's run as it happens, with what its checks
//! print, and the finished entry keeps when each step started and
//! ended, for later runs' estimates.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::{LiveKind, Stage, Tone};
use support::*;

/// A build that says what it builds, and a test check run as nextest
/// reports it.
const BUILD: &str =
    "echo 'queue-check: harness: cargo build -p a'; echo '   Compiling a v0.1.0 (/a)'";
const TEST: &str = "echo '    Starting 2 tests across 1 binary'; \
                    echo '        PASS [   0.001s] a tests::one'; \
                    echo '        PASS [   0.001s] a tests::two'; \
                    echo 'queue-check: note: postgres: live tests ran on postgres:17'";

/// `kinds` are every step in order, the check's lines, its test count
/// and status, then the landing and the run's end.
fn heard_a_whole_run(kinds: &[LiveKind]) {
    let stages: Vec<Stage> = kinds
        .iter()
        .filter_map(|kind| match kind {
            LiveKind::Stage { stage, .. } => Some(*stage),
            _ => None,
        })
        .collect();
    assert_eq!(stages, Stage::ALL, "{kinds:#?}");
    let lines: Vec<&str> = kinds
        .iter()
        .filter_map(|kind| match kind {
            LiveKind::Line { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for said in [
        "harness: building",
        "running 2 tests",
        "postgres: live tests ran on postgres:17",
    ] {
        assert!(lines.contains(&said), "{said} in {lines:#?}");
    }
    assert!(
        kinds.contains(&LiveKind::Tests { done: 2, total: 2 }),
        "{kinds:#?}"
    );
    assert!(kinds.contains(&LiveKind::Status {
        text: "compiling a".to_string()
    }));
    assert!(matches!(
        kinds.iter().rev().nth(1),
        Some(LiveKind::Line { tone: Tone::Good, text }) if text.starts_with("landed: ")
    ));
    assert_eq!(kinds.last(), Some(&LiveKind::Ended { passed: true }));
}

#[tokio::test]
async fn a_listener_hears_each_step_and_line_and_the_entry_keeps_its_stages() {
    if !has_git() {
        return;
    }
    let world = world();
    let config = QueueConfig {
        build: Some(BUILD.to_string()),
        test: Some(TEST.to_string()),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let (_, mut heard) = queue.feed().subscribe();
    let request = agent_pushes(&world, "aura/live", "l.txt", "l\n");
    let id = queue.enqueue(request).await.unwrap().id().clone();

    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);

    let mut kinds = Vec::new();
    while let Ok(event) = heard.try_recv() {
        assert_eq!(event.id, id);
        kinds.push(event.kind);
    }
    heard_a_whole_run(&kinds);
    let kept: Vec<(Stage, Option<bool>)> =
        done.stages.iter().map(|m| (m.stage, m.passed)).collect();
    assert_eq!(
        kept,
        Stage::ALL.map(|stage| (stage, Some(true))),
        "saved when it finished"
    );
    let saved = queue.entries().await;
    assert_eq!(saved[0].stages, done.stages, "and on disk");
}

#[tokio::test]
async fn a_failed_check_ends_its_step_failed() {
    if !has_git() {
        return;
    }
    let world = world();
    let config = QueueConfig {
        build: Some("echo 'error[E0425]: cannot find value `x`'; false".to_string()),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let (_, mut heard) = queue.feed().subscribe();
    let request = agent_pushes(&world, "aura/broken", "b.txt", "b\n");
    queue.enqueue(request).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Failed);
    let last = done.stages.last().unwrap();
    assert_eq!((last.stage, last.passed), (Stage::Build, Some(false)));
    let mut bad = Vec::new();
    while let Ok(event) = heard.try_recv() {
        if let LiveKind::Line {
            text,
            tone: Tone::Bad,
        } = event.kind
        {
            bad.push(text);
        }
    }
    assert!(
        bad.iter().any(|line| line.starts_with("error[E0425]")),
        "{bad:?}"
    );
    assert!(
        bad.iter().any(|line| line.starts_with("failed: ")),
        "{bad:?}"
    );
}
