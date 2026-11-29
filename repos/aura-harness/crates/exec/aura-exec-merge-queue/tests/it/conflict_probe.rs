//! The early conflict probe against real git: what the queue's merge at
//! the entry's turn would find, learned when it is queued.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::conflict_probe::probe;
use std::time::Duration;
use support::*;

const TIMEOUT: Duration = Duration::from_secs(60);

/// `main` on origin moves on with `file` set to `text`, as another
/// entry's merge would.
fn main_moves(world: &World, file: &str, text: &str) -> String {
    git(
        &world.agent,
        &["checkout", "-q", "-B", "elsewhere", "origin/main"],
    );
    let tip = commit(&world.agent, file, text);
    git(&world.agent, &["push", "-q", "origin", "elsewhere:main"]);
    tip
}

#[tokio::test]
async fn a_queued_entry_that_would_conflict_is_found_before_its_turn() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, _processor) = queue(&world, QueueConfig::unchecked("main")).await;
    queue
        .enqueue(agent_pushes(&world, "aura/a", "README", "mine\n"))
        .await
        .unwrap();
    let entry = queue.entries().await.remove(0);
    let repo = repo(&world).await;
    assert_eq!(probe(&repo, "main", &entry, TIMEOUT).await.unwrap(), None);

    // Main moves on and changes the same lines: the entry would conflict.
    let tip = main_moves(&world, "README", "theirs\n");
    let found = probe(&repo, "main", &entry, TIMEOUT)
        .await
        .unwrap()
        .expect("a conflict");
    assert_eq!(found.files, ["README"]);
    assert_eq!(found.target_tip, tip);
    let left = git(&world.hub, &["for-each-ref", "refs/aura-queue/probe/"]);
    assert!(left.is_empty(), "no probe refs left: {left}");
    assert_eq!(
        queue.entries().await[0].status,
        MergeStatus::Queued,
        "a warning only: it stays queued"
    );
}

#[tokio::test]
async fn a_conflict_only_in_generated_files_is_not_reported() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, _processor) = queue(&world, QueueConfig::unchecked("main")).await;
    queue
        .enqueue(agent_pushes(&world, "aura/a", "CHANGELOG.md", "### Mine\n"))
        .await
        .unwrap();
    main_moves(&world, "CHANGELOG.md", "### Theirs\n");
    let entry = queue.entries().await.remove(0);
    let repo = repo(&world).await;
    assert_eq!(
        probe(&repo, "main", &entry, TIMEOUT).await.unwrap(),
        None,
        "the queue resolves CHANGELOG.md itself"
    );
}
