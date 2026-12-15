//! A check that hangs is cut off at its time limit and fails its entry
//! at once, saying so: it is not run again to tell a flaky test from a
//! broken one, which would cost the queue the limit twice more.
//!
//! The repo's `sh ci/cargo test` stands in for `cargo test`: it counts
//! its runs, prints a libtest failure, and then hangs.
//!
//! A check that prints nothing for its silence limit is cut off the same
//! way, long before its whole limit: in a batch, the batch is narrowed
//! down, the entries that pass land, and the silent one fails alone, once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use std::time::Duration;
use support::*;

const HANGING_CARGO: &str = r#"#!/bin/sh
echo run >> "$(cat runs.txt)"
echo "test stuck ... FAILED"; echo; echo "failures:"; echo; echo "---- stuck stdout ----"
echo "waiting for a database"; echo; echo "failures:"; echo "    stuck"
sleep 30
"#;

#[tokio::test]
async fn a_hanging_check_fails_its_entry_once_when_its_time_runs_out() {
    if !has_git() {
        return;
    }
    let world = world();
    let runs = world.root.path().join("runs");
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join("ci")).unwrap();
    std::fs::write(agent.join("ci/cargo"), HANGING_CARGO).unwrap();
    std::fs::write(agent.join("runs.txt"), runs.to_str().unwrap()).unwrap();
    git(agent, &["add", "-A"]);
    git(agent, &["commit", "-qm", "a check that hangs"]);
    git(agent, &["push", "-q", "origin", "HEAD:main"]);
    let config = QueueConfig {
        test: Some("sh ci/cargo test".to_string()),
        check_timeout: Duration::from_secs(1),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let request = agent_pushes(&world, "aura/hangs-rus207", "a.txt", "a\n");
    queue.enqueue(request).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    let reason = done
        .failure
        .map(|failure| failure.reason)
        .unwrap_or_default();
    assert!(
        reason.contains("check timed out after 1 s"),
        "the reason says it timed out: {reason}"
    );
    let ran = std::fs::read_to_string(&runs).unwrap_or_default();
    assert_eq!(ran.lines().count(), 1, "the hung check ran once");
}

/// A test check that notes each run of a merge holding `silent.txt`, and
/// then prints nothing for good on it; other merges pass at once.
fn silent_test(world: &World) -> String {
    let log = world.root.path().join("silent-runs");
    format!(
        "echo testing; if [ -f silent.txt ]; then echo run >> \"{}\"; sleep 30; fi",
        log.display()
    )
}

#[tokio::test]
async fn a_silent_batch_is_narrowed_down_and_its_silent_entry_fails_alone_once() {
    if !has_git() {
        return;
    }
    let world = world();
    let config = QueueConfig {
        test: Some(silent_test(&world)),
        batch: 2,
        check_timeout: Duration::from_secs(60),
        check_silence: Duration::from_secs(1),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    for (branch, file) in [("aura/good", "good.txt"), ("aura/silent", "silent.txt")] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }
    let started = std::time::Instant::now();

    while processor.process_step().await.unwrap().is_some() {}

    assert!(
        started.elapsed() < Duration::from_secs(30),
        "cut off by the silence limit, not the whole one"
    );
    let entries = queue.entries().await;
    let of = |branch: &str| entries.iter().find(|e| e.branch == branch).unwrap();
    assert_eq!(of("aura/good").status, MergeStatus::Merged);
    let silent = of("aura/silent");
    assert_eq!(silent.status, MergeStatus::Failed, "{:?}", silent.detail);
    let reason = silent
        .failure
        .as_ref()
        .map(|failure| failure.reason.as_str())
        .unwrap_or_default();
    assert!(
        reason.contains("check printed nothing for 1 s"),
        "the reason says it went silent: {reason}"
    );
    assert_eq!(silent.attempts, 1, "the batch cost it no attempt");
    let runs = std::fs::read_to_string(world.root.path().join("silent-runs")).unwrap();
    assert_eq!(
        runs.lines().count(),
        2,
        "once in the batch, once alone, and never run again"
    );
}
