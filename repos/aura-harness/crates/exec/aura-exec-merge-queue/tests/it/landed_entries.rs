//! An entry whose commit is on the target already is merged, even when
//! its branch is gone: a copy queued again after it landed is no failure.
//! A branch kept with no commits beyond the target lands as a no-op too,
//! without asking GitHub to open a PR it would refuse, and the same head
//! is never queued again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::forge::FakeForge;
use crate::support::*;
use aura_exec_merge_queue::Enqueued;

#[tokio::test]
async fn an_entry_already_on_the_target_with_its_branch_gone_is_merged() {
    if !has_git() {
        return;
    }
    let world = world();
    let request = agent_pushes(&world, "aura/done-rus1", "a.txt", "a\n");
    let head = request.push.head.clone();
    // It landed some other way, and its branch was deleted.
    git(
        &world.agent,
        &["push", "-q", "origin", &format!("{head}:refs/heads/main")],
    );
    git(
        &world.agent,
        &["push", "-q", "origin", "--delete", "aura/done-rus1"],
    );
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    queue.enqueue(request).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert!(done.detail.unwrap_or_default().contains("already"));
}

#[tokio::test]
async fn a_fully_merged_branch_lands_as_a_no_op_without_a_pr() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let request = agent_pushes(&world, "aura/merged-rus1", "a.txt", "a\n");
    let head = request.push.head.clone();
    // It is on main already, and its branch is still on origin.
    git(&world.origin, &["update-ref", "refs/heads/main", &head]);
    queue.enqueue(request.clone()).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.clone().unwrap_or_default();
    assert!(detail.contains("landed already"), "{detail}");
    assert_eq!(forge.create_calls(), 0, "no gh pr create");
    assert!(forge.prs.lock().unwrap().is_empty());
    assert_eq!(forge.tip("aura/merged-rus1"), None, "its branch is deleted");

    // The same head reported again (a re-read turn, a ship again) is
    // not a new entry.
    let again = queue.enqueue(request).await.unwrap();
    assert_eq!(again, Enqueued::Duplicate(done.id));
    assert_eq!(queue.entries().await.len(), 1);
}
