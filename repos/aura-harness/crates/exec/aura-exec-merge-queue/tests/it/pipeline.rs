//! Pipelines on a bare origin: several batches checked at once, each on
//! a check worker of its own, the passing ones from the front landed in
//! one move to a tested tip; a failing later batch lands the ones before
//! it and is narrowed down after; a failing first batch lands nothing
//! and the culprit fails alone; and `pipeline` off checks one batch at
//! a time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::{FailureKind, MergeEntry};
use support::*;

/// A test check that records the commit it ran on and the folder it ran
/// in, then fails when `bad.txt` is there.
fn recording_test(world: &World) -> String {
    let log = world.root.path().join("tested.log");
    format!(
        "echo \"$(git rev-parse HEAD) $(pwd)\" >> \"{}\"; test ! -f bad.txt",
        log.display()
    )
}

/// Every `(commit, folder)` the test check ran in, in the order they
/// finished.
fn tested(world: &World) -> Vec<(String, String)> {
    let log = world.root.path().join("tested.log");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(|line| {
            let (commit, folder) = line.split_once(' ').unwrap_or((line, ""));
            (commit.to_string(), folder.to_string())
        })
        .collect()
}

fn tested_commits(world: &World) -> Vec<String> {
    tested(world)
        .into_iter()
        .map(|(commit, _)| commit)
        .collect()
}

/// Every commit origin's main pointed at after `before`, from its reflog.
fn main_moves(world: &World, before: &str) -> Vec<String> {
    let listed = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    let mut moves: Vec<String> = listed
        .lines()
        .take_while(|sha| *sha != before)
        .map(str::to_string)
        .collect();
    moves.reverse();
    moves
}

fn recorded_world() -> World {
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    world
}

fn pipelined(world: &World, batch: usize, pipeline: usize) -> QueueConfig {
    QueueConfig {
        test: Some(recording_test(world)),
        batch,
        pipeline,
        ..QueueConfig::unchecked("main")
    }
}

async fn enqueue_all(queue: &MergeQueue, world: &World, branches: &[(&str, &str)]) {
    for (branch, file) in branches {
        queue
            .enqueue(agent_pushes(world, branch, file, "x\n"))
            .await
            .unwrap();
    }
}

async fn run_all(processor: &Processor) {
    while processor.process_step().await.unwrap().is_some() {}
}

fn by_branch<'a>(entries: &'a [MergeEntry], branch: &str) -> &'a MergeEntry {
    entries.iter().find(|entry| entry.branch == branch).unwrap()
}

#[tokio::test]
async fn two_batches_are_checked_at_once_on_two_workers_and_land_in_one_move() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let (queue, processor) = queue(&world, pipelined(&world, 2, 2)).await;
    let before = origin_main(&world);
    let branches = [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
        ("aura/d", "d.txt"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    let finished = processor.process_step().await.unwrap().unwrap();

    let landed: Vec<&str> = finished.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(landed, ["aura/a", "aura/b", "aura/c", "aura/d"]);
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
    let main = origin_main(&world);
    let links: Vec<String> = finished.iter().map(|e| e.merged.clone().unwrap()).collect();
    assert_eq!(links[3], main);
    // Each batch's tip was checked once, in a worktree of its own.
    let runs = tested(&world);
    assert_eq!(runs.len(), 2, "{runs:?}");
    let commits: Vec<&str> = runs.iter().map(|(c, _)| c.as_str()).collect();
    assert!(commits.contains(&links[1].as_str()), "{runs:?}");
    assert!(commits.contains(&main.as_str()), "{runs:?}");
    assert_ne!(runs[0].1, runs[1].1, "two workers: {runs:?}");
    // Main moved once, straight to the last tested tip.
    assert_eq!(main_moves(&world, &before), std::slice::from_ref(&main));
}

#[tokio::test]
async fn the_batches_checks_run_at_the_same_time() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let marks = world.root.path().join("marks");
    std::fs::create_dir_all(&marks).unwrap();
    // Each check marks its start, then passes only once both have: run
    // one after the other, the first would give up waiting and fail.
    let test = format!(
        "touch \"{m}/$(basename \"$(pwd)\")\"; for i in $(seq 1 100); do \
         [ \"$(ls \"{m}\" | wc -l)\" -ge 2 ] && exit 0; sleep 0.1; done; exit 1",
        m = marks.display()
    );
    let config = QueueConfig {
        test: Some(test),
        ..pipelined(&world, 1, 2)
    };
    let (queue, processor) = queue(&world, config).await;
    enqueue_all(&queue, &world, &[("aura/a", "a.txt"), ("aura/b", "b.txt")]).await;

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 2, "{finished:?}");
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
}

#[tokio::test]
async fn a_failing_later_batch_lands_the_ones_before_it_and_is_narrowed_down() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let (queue, processor) = queue(&world, pipelined(&world, 2, 2)).await;
    let before = origin_main(&world);
    let branches = [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/bad", "bad.txt"),
        ("aura/d", "d.txt"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    let first = processor.process_step().await.unwrap().unwrap();
    let landed: Vec<&str> = first.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(landed, ["aura/a", "aura/b"], "the passing batch landed");

    run_all(&processor).await;

    let entries = queue.entries().await;
    for branch in ["aura/a", "aura/b", "aura/d"] {
        assert_eq!(
            by_branch(&entries, branch).status,
            MergeStatus::Merged,
            "{branch}"
        );
    }
    let bad = by_branch(&entries, "aura/bad");
    assert_eq!(bad.status, MergeStatus::Failed);
    assert_eq!(bad.failure.as_ref().unwrap().kind, FailureKind::Check);
    assert_eq!(bad.attempts, 1, "only its run alone is charged");
    let tested = tested_commits(&world);
    let moves = main_moves(&world, &before);
    assert!(
        moves.iter().all(|sha| tested.contains(sha)),
        "{moves:?} {tested:?}"
    );
}

#[tokio::test]
async fn a_failing_first_batch_lands_nothing_of_the_pipeline_and_its_culprit_fails_alone() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let (queue, processor) = queue(&world, pipelined(&world, 2, 2)).await;
    let before = origin_main(&world);
    let branches = [
        ("aura/bad", "bad.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
        ("aura/d", "d.txt"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    let first = processor.process_step().await.unwrap().unwrap();
    assert!(first.is_empty(), "nothing lands from a failing first batch");
    assert_eq!(origin_main(&world), before);

    run_all(&processor).await;

    let entries = queue.entries().await;
    let bad = by_branch(&entries, "aura/bad");
    assert_eq!(bad.status, MergeStatus::Failed);
    assert_eq!(bad.attempts, 1);
    for branch in ["aura/b", "aura/c", "aura/d"] {
        assert_eq!(
            by_branch(&entries, branch).status,
            MergeStatus::Merged,
            "{branch}"
        );
    }
    let tested = tested_commits(&world);
    let moves = main_moves(&world, &before);
    assert!(!moves.is_empty());
    assert!(
        moves.iter().all(|sha| tested.contains(sha)),
        "{moves:?} {tested:?}"
    );
}

#[tokio::test]
async fn without_a_pipeline_one_batch_is_checked_at_a_time() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let (queue, processor) = queue(&world, pipelined(&world, 2, 1)).await;
    let branches = [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    let first = processor.process_step().await.unwrap().unwrap();

    assert_eq!(first.len(), 2, "one batch of two");
    assert_eq!(tested(&world).len(), 1);
    run_all(&processor).await;
    let entries = queue.entries().await;
    assert_eq!(by_branch(&entries, "aura/c").status, MergeStatus::Merged);
}
