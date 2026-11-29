//! The scan of GitHub's open PRs: a PR the queue never heard of is
//! queued once as its agent's and lands; a moved head is queued again;
//! a refused sign-in fails clearly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::forge::{ForgeError, GhForge, PrState, RepoSlug};
use aura_exec_merge_queue::scan::{scan, ScanError};
use aura_exec_merge_queue::Origin;
use support::forge::FakeForge;
use support::*;

/// Every agent code belongs to the agent `RUS1`.
fn owner(code: &str) -> Option<Origin> {
    (code == "rus1").then(|| Origin {
        agent: Some("ab".repeat(32)),
        agent_name: Some("RUS1".to_string()),
        ..Origin::default()
    })
}

/// `branch` pushed to origin by hand, with a PR opened by hand.
fn hand_pushed(world: &World, forge: &FakeForge, branch: &str, file: &str) -> String {
    let head = agent_pushes(world, branch, file, "x\n").push.head;
    forge.open_by_hand(branch, "main");
    head
}

#[tokio::test]
async fn a_hand_pushed_pr_is_queued_once_and_lands() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let head = hand_pushed(&world, &forge, "aura/by-hand-rus1", "a.txt");

    let report = scan(&queue, forge.as_ref(), "main", &owner).await.unwrap();
    assert_eq!(report.queued.len(), 1, "{:?}", report.skipped);
    let again = scan(&queue, forge.as_ref(), "main", &owner).await.unwrap();
    assert!(again.queued.is_empty(), "queued once");
    assert_eq!(again.skipped[0].1, "its head is in the queue already");

    let entry = queue.entries().await.remove(0);
    assert_eq!(entry.head, head);
    assert!(entry.origin.found_on_github);
    assert_eq!(entry.origin.agent_name.as_deref(), Some("RUS1"));

    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(forge.pr_of("aura/by-hand-rus1").state, PrState::Merged);
    assert!(scan(&queue, forge.as_ref(), "main", &owner)
        .await
        .unwrap()
        .queued
        .is_empty());
}

#[tokio::test]
async fn a_moved_head_is_queued_again_and_an_unknown_owner_is_skipped() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, _processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let first = hand_pushed(&world, &forge, "aura/moving-rus1", "a.txt");
    hand_pushed(&world, &forge, "aura/stranger-rus99", "b.txt");
    let report = scan(&queue, forge.as_ref(), "main", &owner).await.unwrap();
    assert_eq!(report.queued.len(), 1);
    assert!(report
        .skipped
        .iter()
        .any(|(_, why)| why == "no agent has code rus99"));

    // Pushed again by hand: the head moved.
    git(&world.agent, &["checkout", "-q", "aura/moving-rus1"]);
    let moved = commit(&world.agent, "a2.txt", "y\n");
    git(&world.agent, &["push", "-q", "origin", "aura/moving-rus1"]);
    assert_ne!(moved, first);
    let report = scan(&queue, forge.as_ref(), "main", &owner).await.unwrap();
    assert_eq!(report.queued.len(), 1, "{:?}", report.skipped);
    let entries = queue.entries().await;
    assert_eq!(entries.len(), 1, "the queued entry takes the new head");
    assert_eq!(entries[0].head, moved);
}

/// A `gh` that refuses the credentials the way GitHub does.
fn refusing_gh(dir: &std::path::Path) -> std::path::PathBuf {
    let gh = dir.join("gh");
    std::fs::write(
        &gh,
        "#!/bin/sh\necho 'HTTP 401: Bad credentials (https://api.github.com/graphql)' >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    wait_until_runnable(&gh);
    gh
}

/// Wait until `program`, just written, can run. A test forking a process
/// on another thread while it was being written holds a copy of its
/// write handle until that child execs, and running it meanwhile fails
/// with "Text file busy" (ETXTBSY), which made this test flaky.
fn wait_until_runnable(program: &std::path::Path) {
    const ETXTBSY: i32 = 26;
    for _ in 0..200 {
        match std::process::Command::new(program).output() {
            Err(e) if e.raw_os_error() == Some(ETXTBSY) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => return,
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_refused_sign_in_fails_clearly_and_queues_nothing() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, _processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let dir = tempfile::tempdir().unwrap();
    let forge = GhForge::new(RepoSlug {
        owner: "o".to_string(),
        name: "r".to_string(),
    })
    .with_program(refusing_gh(dir.path()));
    let err = scan(&queue, &forge, "main", &owner).await.unwrap_err();
    let said = err.to_string();
    assert!(
        matches!(&err, ScanError::Forge(ForgeError::Failed(_))),
        "{said}"
    );
    assert!(
        said.contains("401/403") && said.contains("gh auth login"),
        "{said}"
    );
    assert!(queue.entries().await.is_empty());
}

#[tokio::test]
async fn an_archived_failed_head_with_its_pr_still_open_is_not_queued_again() {
    if !has_git() {
        return;
    }
    use aura_exec_merge_queue::{GitIntegrator, Limits, MergeQueue};
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let repo = repo(&world).await;
    let config = QueueConfig {
        test: Some("false".to_string()),
        ..QueueConfig::unchecked("main")
    };
    let integrator = GitIntegrator::new(repo.clone(), config).with_forge(Arc::clone(&forge) as _);
    // Every finished entry is archived at once.
    let limits = Limits {
        keep_finished: 0,
        ..Limits::default()
    };
    let queue = MergeQueue::open(repo, Arc::new(integrator), limits)
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    hand_pushed(&world, &forge, "aura/failing-rus1", "f.txt");
    assert_eq!(
        scan(&queue, forge.as_ref(), "main", &owner)
            .await
            .unwrap()
            .queued
            .len(),
        1
    );
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    assert_eq!(forge.pr_of("aura/failing-rus1").state, PrState::Open);
    assert!(queue.entries().await.is_empty(), "archived");

    let again = scan(&queue, forge.as_ref(), "main", &owner).await.unwrap();
    assert!(again.queued.is_empty(), "{:?}", again.skipped);
    assert_eq!(again.skipped[0].1, "its head is in the queue already");
}
