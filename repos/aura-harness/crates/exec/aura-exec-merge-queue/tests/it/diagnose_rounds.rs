//! A failed batch narrowed down on one target tip runs its failing
//! tests on that tip once: the first round finds them passing there, and
//! the rounds after it, on the same tip, blame the merge without checking
//! the target out and running them on it again (q1260 on 2026-12-06,
//! three rounds of 12 to 14 minutes).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use support::*;

fn status_of(entries: &[aura_exec_merge_queue::MergeEntry], branch: &str) -> MergeStatus {
    entries.iter().find(|e| e.branch == branch).unwrap().status
}

/// A `cargo test` stand-in printing libtest's lines: it records the
/// commit it runs on and fails while the tree has `entry-breaks.txt`.
const FAKE_CARGO: &str = r#"#!/bin/sh
git rev-parse HEAD >> "$(cat runs.txt)"
if [ -f entry-breaks.txt ]; then
  echo "test entry_case ... FAILED"; echo; echo "failures:"; echo
  echo "---- entry_case stdout ----"; echo "assertion failed: the entry broke it"; echo
  echo "failures:"; echo "    entry_case"; exit 101
fi
echo "test result: ok. 3 passed"
"#;

#[tokio::test]
async fn a_narrowed_down_batch_runs_its_failing_tests_on_the_target_once() {
    if !has_git() {
        return;
    }
    let world = world();
    let runs = world.root.path().join("runs.log");
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join("ci")).unwrap();
    std::fs::write(agent.join("ci/cargo"), FAKE_CARGO).unwrap();
    std::fs::write(agent.join("runs.txt"), runs.display().to_string()).unwrap();
    git(agent, &["add", "-A"]);
    git(agent, &["commit", "-qm", "fake cargo"]);
    git(agent, &["push", "-q", "origin", "HEAD:main"]);
    git(agent, &["fetch", "-q", "origin"]);
    let config = QueueConfig {
        test: Some("sh ci/cargo test".to_string()),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let target = origin_main(&world);
    for (branch, file) in [("aura/bad", "entry-breaks.txt"), ("aura/a", "a.txt")] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    while processor.process_step().await.unwrap().is_some() {}

    let entries = queue.entries().await;
    assert_eq!(status_of(&entries, "aura/bad"), MergeStatus::Failed);
    assert_eq!(status_of(&entries, "aura/a"), MergeStatus::Merged);
    let bad = entries.iter().find(|e| e.branch == "aura/bad").unwrap();
    let reason = &bad.failure.as_ref().unwrap().reason;
    assert!(reason.contains("pass on main"), "{reason}");
    let on_target = std::fs::read_to_string(&runs)
        .unwrap()
        .lines()
        .filter(|commit| *commit == target)
        .count();
    assert_eq!(
        on_target, 1,
        "the batch's round ran them there; its culprit's didn't"
    );
}
