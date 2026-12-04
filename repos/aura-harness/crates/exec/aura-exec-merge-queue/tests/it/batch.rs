//! Batches on a bare origin: by default every entry tested and landed on
//! its own; with a batch size, several entries tested as one merge, landed
//! in order at exactly the tested commit; a failing batch narrowed down
//! until its culprit fails alone and the others land, whether the culprit
//! is in the middle or at the front; a conflict ending a
//! batch; PRs merging together; `batch` in the target's config turning
//! batches on; and a batch's checks told to run every test
//! (`AURA_QUEUE_BATCH=1`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::forge::{CheckState, PrState};
use aura_exec_merge_queue::{FailureKind, MergeEntry};
use support::forge::FakeForge;
use support::*;

/// A test check that records the commit it ran on and the base the
/// queue gave it, then fails when `bad.txt` is there. It has no single
/// quotes, so it fits a TOML literal string.
fn recording_test(world: &World) -> String {
    let log = world.root.path().join("tested.log");
    format!(
        "echo \"$(git rev-parse HEAD) $AURA_QUEUE_BASE\" >> \"{}\"; test ! -f bad.txt",
        log.display()
    )
}

/// Every `(commit, base)` the test check ran on, in order.
fn tested(world: &World) -> Vec<(String, String)> {
    let log = world.root.path().join("tested.log");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(|line| {
            let (commit, base) = line.split_once(' ').unwrap_or((line, ""));
            (commit.to_string(), base.to_string())
        })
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

fn first_parent(world: &World, commit: &str) -> String {
    git(&world.hub, &["rev-parse", &format!("{commit}^1")])
}

/// Whether origin's `commit` holds `ancestor`.
fn is_ancestor(world: &World, ancestor: &str, commit: &str) -> bool {
    Command::new("git")
        .args(["merge-base", "--is-ancestor", ancestor, commit])
        .current_dir(&world.origin)
        .status()
        .unwrap()
        .success()
}

async fn run_all(processor: &Processor) {
    while processor.process_step().await.unwrap().is_some() {}
}

fn by_branch<'a>(entries: &'a [MergeEntry], branch: &str) -> &'a MergeEntry {
    entries.iter().find(|entry| entry.branch == branch).unwrap()
}

#[tokio::test]
async fn a_batch_of_three_lands_in_order_at_the_one_tested_commit() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    let finished = processor.process_step().await.unwrap().unwrap();

    let branches: Vec<&str> = finished.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["aura/a", "aura/b", "aura/c"]);
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
    let main = origin_main(&world);
    // One test run, on the batch's tip, with the target it was built on.
    assert_eq!(tested(&world), [(main.clone(), before.clone())]);
    // Main moved once, straight to the tested tip.
    assert_eq!(main_moves(&world, &before), std::slice::from_ref(&main));
    // Each entry merged as its own link, in order, on the target.
    let links: Vec<String> = finished.iter().map(|e| e.merged.clone().unwrap()).collect();
    assert_eq!(links[2], main);
    assert_eq!(first_parent(&world, &links[2]), links[1]);
    assert_eq!(first_parent(&world, &links[1]), links[0]);
    assert_eq!(first_parent(&world, &links[0]), before);
    assert!(finished[0]
        .detail
        .as_deref()
        .unwrap()
        .contains("batch of 3"));
}

#[tokio::test]
async fn a_batch_with_one_bad_entry_is_narrowed_down_and_the_other_two_land() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/bad", "bad.txt"),
        ("aura/c", "c.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    run_all(&processor).await;

    let entries = queue.entries().await;
    assert_eq!(by_branch(&entries, "aura/a").status, MergeStatus::Merged);
    assert_eq!(by_branch(&entries, "aura/c").status, MergeStatus::Merged);
    let bad = by_branch(&entries, "aura/bad");
    assert_eq!(bad.status, MergeStatus::Failed);
    assert_eq!(bad.failure.as_ref().unwrap().kind, FailureKind::Check);
    assert_eq!(bad.attempts, 1, "a failed batch costs no attempt");
    // Main only ever pointed at commits the test ran on.
    let tested: Vec<String> = tested(&world).into_iter().map(|(c, _)| c).collect();
    let moves = main_moves(&world, &before);
    assert_eq!(moves.len(), 2);
    assert!(
        moves.iter().all(|sha| tested.contains(sha)),
        "{moves:?} {tested:?}"
    );
    let main = origin_main(&world);
    let on_main = |sha: &str| {
        git(&world.hub, &["fetch", "-q", "origin"]);
        Command::new("git")
            .args(["merge-base", "--is-ancestor", sha, &main])
            .current_dir(&world.hub)
            .status()
            .unwrap()
            .success()
    };
    assert!(!on_main(&bad.head));
}

#[tokio::test]
async fn a_bad_entry_at_the_front_of_a_batch_fails_alone_and_the_entries_behind_it_land() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    for (branch, file) in [
        ("aura/bad", "bad.txt"),
        ("aura/a", "a.txt"),
        ("aura/c", "c.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    run_all(&processor).await;

    let entries = queue.entries().await;
    let bad = by_branch(&entries, "aura/bad");
    assert_eq!(bad.status, MergeStatus::Failed);
    assert_eq!(bad.failure.as_ref().unwrap().kind, FailureKind::Check);
    assert_eq!(bad.attempts, 1, "only its run alone is charged");
    // The two behind it aren't stuck: they land, together, once the
    // culprit is out.
    let a = by_branch(&entries, "aura/a");
    let c = by_branch(&entries, "aura/c");
    assert_eq!(
        (a.status, c.status),
        (MergeStatus::Merged, MergeStatus::Merged)
    );
    let moves = main_moves(&world, &before);
    assert_eq!(
        moves,
        [origin_main(&world)],
        "one move, for the batch of two"
    );
    // Main never pointed at the failing batch, nor at anything untested
    // or holding the culprit.
    let tested: Vec<String> = tested(&world).into_iter().map(|(c, _)| c).collect();
    assert!(!moves.contains(&tested[0]), "{moves:?} {tested:?}");
    assert!(
        moves.iter().all(|sha| tested.contains(sha)),
        "{moves:?} {tested:?}"
    );
    assert!(
        !is_ancestor(&world, &bad.head, &moves[0]),
        "the culprit never landed"
    );
}

#[tokio::test]
async fn a_conflict_ends_a_batch_and_the_entry_fails_on_its_own() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    for (branch, file, text) in [
        ("aura/a", "same.txt", "a\n"),
        ("aura/b", "same.txt", "b\n"),
        ("aura/c", "c.txt", "c\n"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, text))
            .await
            .unwrap();
    }

    run_all(&processor).await;

    let entries = queue.entries().await;
    assert_eq!(by_branch(&entries, "aura/a").status, MergeStatus::Merged);
    let b = by_branch(&entries, "aura/b");
    assert_eq!(b.status, MergeStatus::Failed);
    assert_eq!(b.failure.as_ref().unwrap().kind, FailureKind::Conflict);
    assert_eq!(by_branch(&entries, "aura/c").status, MergeStatus::Merged);
}

#[tokio::test]
async fn a_batch_lands_every_pr_with_its_own_link() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, Arc::clone(&forge)).await;
    let before = origin_main(&world);
    let branches = ["aura/a-rus1", "aura/b-rus2", "aura/c-rus3"];
    for (branch, file) in branches.iter().zip(["a.txt", "b.txt", "c.txt"]) {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 3);
    let main = origin_main(&world);
    assert_eq!(main_moves(&world, &before), std::slice::from_ref(&main));
    assert_eq!(tested(&world).len(), 1);
    for (entry, branch) in finished.iter().zip(branches) {
        assert_eq!(entry.status, MergeStatus::Merged);
        let link = entry.merged.clone().unwrap();
        let pr = forge.pr_of(branch);
        assert_eq!(pr.head, entry.head, "the PR's head is the agent's own");
        assert_eq!(forge.status_of(&pr.head), Some(CheckState::Success));
        assert_eq!(forge.status_of(&link), Some(CheckState::Success));
        assert_eq!(entry.pr.as_ref().unwrap().number, pr.number);
        assert!(forge.tip(branch).is_none(), "the merged branch goes");
    }
    // GitHub sees every PR merged: each head is on main.
    for branch in branches {
        let number = forge.pr_of(branch).number;
        let now = aura_exec_merge_queue::forge::Forge::pr(forge.as_ref(), number)
            .await
            .unwrap();
        assert_eq!(now.state, PrState::Merged, "{branch}");
    }
}

#[tokio::test]
async fn by_default_each_entry_is_tested_and_lands_on_its_own() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let config = QueueConfig {
        test: Some(recording_test(&world)),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/bad", "bad.txt"),
        ("aura/c", "c.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    run_all(&processor).await;

    let entries = queue.entries().await;
    assert_eq!(by_branch(&entries, "aura/a").status, MergeStatus::Merged);
    assert_eq!(by_branch(&entries, "aura/bad").status, MergeStatus::Failed);
    assert_eq!(by_branch(&entries, "aura/c").status, MergeStatus::Merged);
    // One test run per entry, and main moved once per landed entry, each
    // time to the commit its own run passed on.
    let tested: Vec<String> = tested(&world).into_iter().map(|(c, _)| c).collect();
    assert_eq!(tested.len(), 3, "{tested:?}");
    let moves = main_moves(&world, &before);
    assert_eq!(moves, [tested[0].clone(), tested[2].clone()]);
}

#[tokio::test]
async fn a_batch_size_in_the_target_config_turns_batches_on() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join(".aura")).unwrap();
    let file = format!("batch = 3\ntest = '{}'\n", recording_test(&world));
    commit(agent, ".aura/merge-queue.toml", &file);
    git(agent, &["push", "-q", "origin", "setup:main"]);
    // The queue reads the size from the target as it last fetched it.
    git(&world.hub, &["pull", "-q", "--ff-only", "origin", "main"]);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/b", "b.txt"),
        ("aura/c", "c.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }

    let finished = processor.process_step().await.unwrap().unwrap();

    assert_eq!(finished.len(), 3, "the three tested together");
    assert!(finished.iter().all(|e| e.status == MergeStatus::Merged));
    assert_eq!(tested(&world).len(), 1, "one test run for the batch");
}

#[tokio::test]
async fn a_batchs_checks_run_every_test_and_an_entry_alones_fail_fast() {
    if !has_git() {
        return;
    }
    let world = recorded_world();
    let log = world.root.path().join("batch-env.log");
    let config = QueueConfig {
        test: Some(format!(
            "echo \"[${{AURA_QUEUE_BATCH:-}}]\" >> \"{}\"; test ! -f bad.txt",
            log.display()
        )),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/bad", "bad.txt"),
        ("aura/c", "c.txt"),
    ] {
        queue
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
    }
    run_all(&processor).await;
    let seen: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    // The batch of three ran with it; narrowed down to one entry, the
    // checks ran without it, failing fast as a lone entry's do.
    assert_eq!(seen.first().map(String::as_str), Some("[1]"), "{seen:?}");
    assert!(seen.iter().any(|run| run == "[]"), "{seen:?}");
    let entries = queue.entries().await;
    assert_eq!(by_branch(&entries, "aura/bad").status, MergeStatus::Failed);
}
