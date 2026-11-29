//! An entry whose commit is on the target already is merged, even when

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! its branch is gone: a copy queued again after it landed is no failure.

use crate::support::*;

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
