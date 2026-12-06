//! Trees on a bare origin: leaves check their groups side by side and
//! land nothing; the root merges what they passed, checks it once and
//! lands it in one move; a group failing on its leaf is narrowed down
//! there while the rest lands; a combination failing at the root lands
//! the groups before the one that breaks it; and a group that conflicts
//! at the root goes back and its entry fails alone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::tree::{PlaceAt, TreePlace};
use aura_exec_merge_queue::{FailureKind, MergeEntry};
use support::*;

/// A test check that records the commit it ran on, then fails as `fails`
/// (a shell test) says.
fn recording_test(world: &World, fails: &str) -> String {
    let log = world.root.path().join("tested.log");
    format!(
        "git rev-parse HEAD >> \"{}\"; ! {{ {fails}; }}",
        log.display()
    )
}

fn tested(world: &World) -> Vec<String> {
    let log = world.root.path().join("tested.log");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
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

/// Two leaves with groups of two, failing when `fails` holds.
fn tree(world: &World, fails: &str) -> QueueConfig {
    QueueConfig {
        test: Some(recording_test(world, fails)),
        batch: 2,
        leaves: 2,
        ..QueueConfig::unchecked("main")
    }
}

async fn enqueue_all(queue: &MergeQueue, world: &World, branches: &[(&str, &str, &str)]) {
    for (branch, file, text) in branches {
        queue
            .enqueue(agent_pushes(world, branch, file, text))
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

/// Whether `entry` landed from the root's chain, not on its own.
fn root_landed(entry: &MergeEntry) -> bool {
    entry
        .detail
        .as_deref()
        .is_some_and(|note| note.contains("landed in a batch"))
}

/// Every move of main since `before` went to a commit a check passed on.
fn every_move_was_checked(world: &World, before: &str) {
    let tested = tested(world);
    let moves = main_moves(world, before);
    assert!(!moves.is_empty());
    assert!(
        moves.iter().all(|sha| tested.contains(sha)),
        "{moves:?} {tested:?}"
    );
}

#[tokio::test]
async fn what_two_leaves_passed_is_checked_once_at_the_root_and_lands_in_one_move() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let (queue, processor) = queue(&world, tree(&world, "false")).await;
    let before = origin_main(&world);
    let branches = [
        ("aura/a", "a.txt", "a\n"),
        ("aura/b", "b.txt", "b\n"),
        ("aura/c", "c.txt", "c\n"),
        ("aura/d", "d.txt", "d\n"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    let first = processor.process_step().await.unwrap().unwrap();
    assert!(first.is_empty(), "a leaf lands nothing");
    assert_eq!(origin_main(&world), before);
    assert_eq!(tested(&world).len(), 2, "each leaf checked its group");
    let entries = queue.entries().await;
    assert!(entries.iter().all(|e| e.status == MergeStatus::Queued));
    assert!(
        entries.iter().all(|e| e
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("waits for the root")),
        "{entries:?}"
    );
    let mut places: Vec<Option<TreePlace>> = entries.iter().map(|e| e.place).collect();
    places.sort_by_key(|place| place.and_then(|place| place.leaf));
    let passed = |leaf| Some(TreePlace::on(leaf, PlaceAt::Passed));
    assert_eq!(
        places,
        [passed(0), passed(0), passed(1), passed(1)],
        "each says which leaf passed it"
    );

    let second = processor.process_step().await.unwrap().unwrap();
    let mut landed: Vec<&str> = second.iter().map(|e| e.branch.as_str()).collect();
    landed.sort_unstable();
    assert_eq!(landed, ["aura/a", "aura/b", "aura/c", "aura/d"]);
    let entries = queue.entries().await;
    assert!(
        entries.iter().all(|e| e.place.is_none()),
        "landed: in no tree"
    );
    assert_eq!(tested(&world).len(), 3, "the root checked once");
    let main = origin_main(&world);
    assert_eq!(tested(&world)[2], main);
    assert_eq!(main_moves(&world, &before), [main]);
}

#[tokio::test]
async fn a_group_failing_on_its_leaf_is_narrowed_down_there_while_the_rest_lands() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let (queue, processor) = queue(&world, tree(&world, "test -f bad.txt")).await;
    let before = origin_main(&world);
    let branches = [
        ("aura/a", "a.txt", "a\n"),
        ("aura/bad", "bad.txt", "x\n"),
        ("aura/c", "c.txt", "c\n"),
        ("aura/d", "d.txt", "d\n"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    run_all(&processor).await;

    let entries = queue.entries().await;
    for branch in ["aura/a", "aura/c", "aura/d"] {
        let entry = by_branch(&entries, branch);
        assert_eq!(entry.status, MergeStatus::Merged, "{branch}: {entry:?}");
    }
    let bad = by_branch(&entries, "aura/bad");
    assert_eq!(bad.status, MergeStatus::Failed);
    assert_eq!(bad.failure.as_ref().unwrap().kind, FailureKind::Check);
    assert_eq!(bad.attempts, 1, "only its run alone is charged");
    assert_eq!(bad.place, None, "failed: in no tree");
    every_move_was_checked(&world, &before);
}

#[tokio::test]
async fn a_combination_failing_at_the_root_lands_the_group_before_the_one_that_breaks_it() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let both = "test -f x.txt && test -f y.txt";
    let config = QueueConfig {
        batch: 1,
        ..tree(&world, both)
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    let branches = [("aura/x", "x.txt", "x\n"), ("aura/y", "y.txt", "y\n")];
    enqueue_all(&queue, &world, &branches).await;

    run_all(&processor).await;

    let entries = queue.entries().await;
    let x = by_branch(&entries, "aura/x");
    assert_eq!(x.status, MergeStatus::Merged);
    assert!(root_landed(x), "landed by the root's probe: {x:?}");
    let y = by_branch(&entries, "aura/y");
    assert_eq!(y.status, MergeStatus::Failed, "{y:?}");
    assert_eq!(y.attempts, 1);
    every_move_was_checked(&world, &before);
}

#[tokio::test]
async fn a_group_conflicting_at_the_root_goes_back_and_its_entry_fails_alone() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let config = QueueConfig {
        batch: 1,
        ..tree(&world, "false")
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    let branches = [
        ("aura/one", "shared.txt", "one\n"),
        ("aura/two", "shared.txt", "two\n"),
    ];
    enqueue_all(&queue, &world, &branches).await;

    run_all(&processor).await;

    let entries = queue.entries().await;
    let one = by_branch(&entries, "aura/one");
    assert_eq!(one.status, MergeStatus::Merged);
    assert!(root_landed(one), "landed by the root: {one:?}");
    let two = by_branch(&entries, "aura/two");
    assert_eq!(two.status, MergeStatus::Failed, "{two:?}");
    assert_eq!(two.failure.as_ref().unwrap().kind, FailureKind::Conflict);
    every_move_was_checked(&world, &before);
}
