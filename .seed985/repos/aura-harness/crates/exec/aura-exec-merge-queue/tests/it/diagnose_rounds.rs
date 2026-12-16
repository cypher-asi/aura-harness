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

/// A script check printing libtest's lines: it records the commit it
/// runs on and fails the test named in `entry-breaks.txt`.
const CHECK: &str = r#"#!/bin/sh
git rev-parse HEAD >> "$(cat runs.txt)"
if [ -f entry-breaks.txt ]; then
  if [ -f flaky.txt ]; then
    mark="$(cat flaky.txt)"
    if [ -f "$mark" ]; then echo "test result: ok. 3 passed"; exit 0; fi
    touch "$mark"
  fi
  name="$(cat entry-breaks.txt)"
  echo "test $name ... FAILED"; echo; echo "failures:"; echo
  echo "---- $name stdout ----"; echo "assertion failed: the entry broke it"; echo
  echo "failures:"; echo "    $name"; exit 101
fi
echo "test result: ok. 3 passed"
"#;

fn setup(world: &World) -> std::path::PathBuf {
    let runs = world.root.path().join("runs.log");
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join("ci")).unwrap();
    std::fs::write(agent.join("ci/check.sh"), CHECK).unwrap();
    std::fs::write(agent.join("runs.txt"), runs.display().to_string()).unwrap();
    git(agent, &["add", "-A"]);
    git(agent, &["commit", "-qm", "script check"]);
    git(agent, &["push", "-q", "origin", "HEAD:main"]);
    git(agent, &["fetch", "-q", "origin"]);
    runs
}

fn config() -> QueueConfig {
    QueueConfig {
        test: Some("sh ci/check.sh".to_string()),
        batch: 4,
        ..QueueConfig::unchecked("main")
    }
}

fn runs_on(runs: &Path, target: &str) -> usize {
    std::fs::read_to_string(runs)
        .unwrap()
        .lines()
        .filter(|commit| *commit == target)
        .count()
}

async fn fail_entry(
    world: &World,
    queue: &MergeQueue,
    processor: &Processor,
    branch: &str,
    test: &str,
) {
    queue
        .enqueue(agent_pushes(world, branch, "entry-breaks.txt", test))
        .await
        .unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    assert_eq!(done.failure.unwrap().tests, vec![test.to_string()]);
}

#[tokio::test]
async fn a_narrowed_down_batch_runs_its_failing_tests_on_the_target_once() {
    if !has_git() {
        return;
    }
    let world = world();
    let runs = setup(&world);
    let (queue, processor) = queue(&world, config()).await;
    let target = origin_main(&world);
    for (branch, file) in [("aura/bad", "entry-breaks.txt"), ("aura/a", "a.txt")] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "entry_case\n"))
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
    assert_eq!(
        runs_on(&runs, &target),
        1,
        "the batch's round ran them there; its culprit's didn't"
    );
    assert_eq!(
        std::fs::read_to_string(&runs).unwrap().lines().count(),
        6,
        "both failing merges still run twice, plus the target and the good entry"
    );
}

#[tokio::test]
async fn a_moved_target_runs_the_full_diagnosis_again() {
    if !has_git() {
        return;
    }
    let world = world();
    let runs = setup(&world);
    let (queue, processor) = queue(&world, config()).await;
    let first_target = origin_main(&world);
    fail_entry(&world, &queue, &processor, "aura/bad", "entry_case").await;
    queue
        .enqueue(agent_pushes(&world, "aura/good", "a.txt", "a"))
        .await
        .unwrap();
    assert_eq!(
        processor.process_next().await.unwrap().unwrap().status,
        MergeStatus::Merged
    );
    let next_target = origin_main(&world);
    assert_ne!(first_target, next_target);
    let before = runs_on(&runs, &next_target);
    fail_entry(&world, &queue, &processor, "aura/bad-again", "entry_case").await;
    assert_eq!(runs_on(&runs, &first_target), 1);
    assert_eq!(runs_on(&runs, &next_target), before + 1);
}

#[tokio::test]
async fn a_new_failing_test_on_the_same_target_runs_the_full_diagnosis() {
    if !has_git() {
        return;
    }
    let world = world();
    let runs = setup(&world);
    let (queue, processor) = queue(&world, config()).await;
    let target = origin_main(&world);
    fail_entry(&world, &queue, &processor, "aura/bad", "entry_case").await;
    fail_entry(&world, &queue, &processor, "aura/other", "another_case").await;
    assert_eq!(runs_on(&runs, &target), 2);
    fail_entry(&world, &queue, &processor, "aura/bad-again", "entry_case").await;
    assert_eq!(runs_on(&runs, &target), 2, "both tests remain cached");
}

#[tokio::test]
async fn a_cached_target_still_gives_a_flaky_merge_its_rerun() {
    if !has_git() {
        return;
    }
    let world = world();
    let runs = setup(&world);
    let (queue, processor) = queue(&world, config()).await;
    let target = origin_main(&world);
    fail_entry(&world, &queue, &processor, "aura/bad", "entry_case").await;
    let mut request = agent_pushes(&world, "aura/flaky", "entry-breaks.txt", "entry_case");
    let mark = world.root.path().join("flaked");
    request.push.head = commit(&world.agent, "flaky.txt", mark.to_str().unwrap());
    git(&world.agent, &["push", "-q", "origin", "aura/flaky"]);
    queue.enqueue(request).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert!(done
        .detail
        .unwrap()
        .contains("flaky, passed when run again: entry_case"));
    assert_eq!(runs_on(&runs, &target), 1);
}
