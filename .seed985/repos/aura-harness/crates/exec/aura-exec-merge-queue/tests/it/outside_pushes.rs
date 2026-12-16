//! Pushes to main the queue didn't make, while entries wait: a "ghost"
//! entry whose code a hand merge brought onto main (its branch deleted,
//! as GitHub does), a branch deleted unmerged, and a PR merged on GitHub
//! by its merge button or squashed. Each leaves the batch with its own
//! record, no entry fails for it, and the others land as one batch.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::forge::Forge;
use aura_exec_merge_queue::{FailureKind, MergeEntry};
use std::sync::atomic::Ordering;
use support::forge::FakeForge;
use support::*;

/// A test check that counts its runs in `tested.log`.
pub(crate) fn counting_test(world: &World) -> String {
    let log = world.root.path().join("tested.log");
    format!("echo run >> \"{}\"", log.display())
}

/// How many times the test check ran.
pub(crate) fn test_runs(world: &World) -> usize {
    let log = world.root.path().join("tested.log");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .count()
}

pub(crate) fn batches_of_four(world: &World) -> QueueConfig {
    QueueConfig {
        test: Some(counting_test(world)),
        batch: 4,
        ..QueueConfig::unchecked("main")
    }
}

/// Queue one push per name: branch `aura/<name>` changing `<name>.txt`.
pub(crate) async fn enqueue_all(world: &World, queue: &MergeQueue, names: &[&str]) {
    for name in names {
        let (branch, file) = (format!("aura/{name}"), format!("{name}.txt"));
        queue
            .enqueue(agent_pushes(world, &branch, &file, "x\n"))
            .await
            .unwrap();
    }
}

/// The agent's clone makes branch `hand`: origin's main with `branch`
/// merged into it by hand. Nothing is pushed.
pub(crate) fn merge_locally(world: &World, branch: &str) {
    let agent = &world.agent;
    git(agent, &["fetch", "-q", "origin"]);
    git(agent, &["checkout", "-q", "-B", "hand", "origin/main"]);
    let theirs = format!("origin/{branch}");
    git(
        agent,
        &["merge", "-q", "--no-ff", "-m", "Merge by hand", &theirs],
    );
}

/// Someone merges `branch` into origin's main by hand and pushes it;
/// GitHub then deletes the branch, its PR being merged.
fn merged_by_hand_and_deleted(world: &World, branch: &str) {
    merge_locally(world, branch);
    let gone = format!(":refs/heads/{branch}");
    git(&world.agent, &["push", "-q", "origin", "hand:main", &gone]);
}

pub(crate) async fn run_all(processor: &Processor) {
    while processor.process_step().await.unwrap().is_some() {}
}

pub(crate) fn by_name<'a>(entries: &'a [MergeEntry], name: &str) -> &'a MergeEntry {
    let branch = format!("aura/{name}");
    entries.iter().find(|entry| entry.branch == branch).unwrap()
}

pub(crate) fn on_main(world: &World, sha: &str) -> bool {
    Command::new("git")
        .args(["merge-base", "--is-ancestor", sha, "main"])
        .current_dir(&world.origin)
        .status()
        .unwrap()
        .success()
}

/// Every entry but `settled` merged, each at its first attempt.
fn the_others_landed(world: &World, entries: &[MergeEntry], settled: &str) {
    for entry in entries.iter().filter(|e| e.branch != settled) {
        assert_eq!(entry.status, MergeStatus::Merged, "{}", entry.branch);
        assert_eq!(entry.attempts, 1, "{}", entry.branch);
        assert!(on_main(world, &entry.head), "{}", entry.branch);
    }
}

#[tokio::test]
async fn a_ghost_entry_is_recorded_landed_and_the_rest_of_its_batch_lands_together() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, batches_of_four(&world)).await;
    enqueue_all(&world, &queue, &["a", "b", "c", "d"]).await;
    merged_by_hand_and_deleted(&world, "aura/b");

    // The first step settles the ghost and tests nothing.
    let settled = processor.process_step().await.unwrap().unwrap();
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].branch, "aura/b");
    assert_eq!(test_runs(&world), 0);
    // The second lands the other three as one batch.
    let landed = processor.process_step().await.unwrap().unwrap();
    assert_eq!(landed.len(), 3);
    assert_eq!(test_runs(&world), 1, "one test run for the batch of three");

    let entries = queue.entries().await;
    let ghost = by_name(&entries, "b");
    assert_eq!(ghost.status, MergeStatus::Merged);
    let detail = ghost.detail.as_deref().unwrap();
    assert!(detail.contains("landed outside the queue"), "{detail}");
    assert!(on_main(&world, ghost.merged.as_deref().unwrap()));
    the_others_landed(&world, &entries, "aura/b");
    assert!(by_name(&entries, "a")
        .detail
        .as_deref()
        .unwrap()
        .contains("batch of 3"));
}

#[tokio::test]
async fn a_deleted_branch_drops_only_its_entry_from_the_batch() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, batches_of_four(&world)).await;
    enqueue_all(&world, &queue, &["a", "b", "c", "d"]).await;
    git(&world.agent, &["push", "-q", "origin", ":aura/c"]);

    run_all(&processor).await;

    let entries = queue.entries().await;
    let gone = by_name(&entries, "c");
    assert_eq!(gone.status, MergeStatus::Failed);
    let failure = gone.failure.as_ref().unwrap();
    assert_eq!(failure.kind, FailureKind::Other);
    assert!(
        failure.reason.contains("aura/c was deleted from origin")
            && failure.reason.contains("push it again"),
        "{}",
        failure.reason
    );
    assert!(!on_main(&world, &gone.head));
    the_others_landed(&world, &entries, "aura/c");
    assert_eq!(test_runs(&world), 1, "the other three, as one batch");
}

/// The queue for `world` landing through PRs on a forge, with a PR
/// opened for each of a, b, c and d.
async fn with_open_prs(world: &World) -> (MergeQueue, Processor, Arc<FakeForge>) {
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(world, batches_of_four(world), Arc::clone(&forge)).await;
    enqueue_all(world, &queue, &["a", "b", "c", "d"]).await;
    for name in ["a", "b", "c", "d"] {
        forge.open_by_hand(&format!("aura/{name}"), "main");
    }
    (queue, processor, forge)
}

#[tokio::test]
async fn a_pr_merged_with_the_merge_button_is_recorded_and_the_rest_batch() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor, forge) = with_open_prs(&world).await;
    let pr = forge.pr_of("aura/b");
    forge.merge(pr.number, &pr.head).await.unwrap();

    run_all(&processor).await;

    let entries = queue.entries().await;
    let merged = by_name(&entries, "b");
    assert_eq!(merged.status, MergeStatus::Merged);
    let detail = merged.detail.as_deref().unwrap();
    assert!(detail.contains("landed outside the queue"), "{detail}");
    assert_eq!(forge.tip("aura/b"), None, "its branch is deleted");
    the_others_landed(&world, &entries, "aura/b");
    assert_eq!(test_runs(&world), 1);
}

#[tokio::test]
async fn a_squashed_pr_whose_branch_is_kept_is_recorded_and_the_rest_batch() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor, forge) = with_open_prs(&world).await;
    let pr = forge.pr_of("aura/b");
    let squashed = forge.squash_merge(pr.number);

    run_all(&processor).await;

    let entries = queue.entries().await;
    let merged = by_name(&entries, "b");
    assert_eq!(merged.status, MergeStatus::Merged);
    assert_eq!(merged.merged.as_deref(), Some(squashed.as_str()));
    let detail = merged.detail.as_deref().unwrap();
    let said = format!("PR #{} was merged outside the queue", pr.number);
    assert!(detail.contains(&said), "{detail}");
    assert_eq!(merged.pr.as_ref().unwrap().number, pr.number);
    the_others_landed(&world, &entries, "aura/b");
    assert_eq!(test_runs(&world), 1);
    // GitHub was asked once per entry, and not again for the batch
    // that followed on the queue's own view of main.
    assert_eq!(forge.merged_asks.load(Ordering::SeqCst), 4);
}
