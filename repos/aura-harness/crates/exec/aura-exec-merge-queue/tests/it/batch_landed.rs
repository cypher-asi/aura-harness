//! Batches around entries that can't join them, on a bare origin: an
//! entry whose commit reached main outside the queue, its branch deleted
//! with its PR, is recorded merged on its own and the others are still
//! tested together; a branch deleted without landing ends the batch at
//! its entry, not before it is built (q1255 and q1259 on 2026-12-06); and
//! a failed batch narrowed down on one target tip runs its failing tests
//! on that tip only once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use support::*;

/// A test check that records the commit it ran on, then fails when
/// `bad.txt` is there.
fn recording_test(world: &World) -> String {
    let log = world.root.path().join("tested.log");
    format!(
        "git rev-parse HEAD >> \"{}\"; test ! -f bad.txt",
        log.display()
    )
}

/// Every commit the test check ran on, in order.
fn tested(world: &World) -> Vec<String> {
    let log = world.root.path().join("tested.log");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn batch_config(world: &World) -> QueueConfig {
    QueueConfig {
        test: Some(recording_test(world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    }
}

fn status_of(entries: &[aura_exec_merge_queue::MergeEntry], branch: &str) -> MergeStatus {
    entries.iter().find(|e| e.branch == branch).unwrap().status
}

#[tokio::test]
async fn an_entry_landed_by_hand_with_its_branch_gone_leaves_the_others_one_batch() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, batch_config(&world)).await;
    let mut heads = Vec::new();
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
    ] {
        let request = agent_pushes(&world, branch, file, "x\n");
        heads.push(request.push.head.clone());
        queue.enqueue(request).await.unwrap();
    }
    // Someone pushes b's commit to main by hand, and its branch goes.
    git(
        &world.agent,
        &["push", "-q", "origin", &format!("{}:main", heads[1])],
    );
    git(
        &world.agent,
        &["push", "-q", "origin", "--delete", "aura/b"],
    );

    let finished = processor.process_step().await.unwrap().unwrap();

    let branches: Vec<&str> = finished.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["aura/b", "aura/a", "aura/c"]);
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
    assert!(finished[0].detail.as_deref().unwrap().contains("already"));
    assert!(finished[1]
        .detail
        .as_deref()
        .unwrap()
        .contains("batch of 2"));
    assert_eq!(tested(&world), [origin_main(&world)], "one test run");
}

#[tokio::test]
async fn a_branch_gone_without_landing_ends_the_batch_at_its_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, batch_config(&world)).await;
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/gone", "gone.txt"),
        ("aura/d", "d.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }
    git(
        &world.agent,
        &["push", "-q", "origin", "--delete", "aura/gone"],
    );

    let finished = processor.process_step().await.unwrap().unwrap();

    let branches: Vec<&str> = finished.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["aura/a", "aura/b"], "tested together");
    assert!(finished[0]
        .detail
        .as_deref()
        .unwrap()
        .contains("batch of 2"));
    while processor.process_step().await.unwrap().is_some() {}
    let entries = queue.entries().await;
    assert_eq!(status_of(&entries, "aura/gone"), MergeStatus::Failed);
    assert_eq!(status_of(&entries, "aura/d"), MergeStatus::Merged);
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
