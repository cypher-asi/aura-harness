//! A check that hangs is cut off at its time limit and fails its entry
//! at once, saying so: it is not run again to tell a flaky test from a
//! broken one, which would cost the queue the limit twice more.
//!
//! The repo's `sh ci/cargo test` stands in for `cargo test`: it counts
//! its runs, prints a libtest failure, and then hangs.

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
