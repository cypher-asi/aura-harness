//! The scan of GitHub's open PRs: a PR the queue never heard of is
//! queued once as its agent's and lands; a moved head is queued again;
//! a refused sign-in fails clearly; a head an older queue left on a
//! branch is not queued.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::forge::{ForgeError, GhForge, PrState, RepoSlug};
use aura_exec_merge_queue::scan::{scan, ScanError};
use aura_exec_merge_queue::Origin;
use support::forge::FakeForge;
use support::*;

#[tokio::test]
async fn observed_push_is_skipped_only_when_its_head_is_on_target() {
    use aura_exec_merge_queue::scan::branches::holds_push;

    if !has_git() {
        return;
    }
    let world = world();
    let push = agent_pushes(&world, "aura/topic-rus1", "topic", "work\n").push;
    assert!(!holds_push(&world.agent, "main", &push).await);
    git(&world.agent, &["push", "origin", "HEAD:main"]);
    assert!(holds_push(&world.hub, "main", &push).await);

    // The target advanced outside the hub; its tracking ref is stale.
    commit(&world.agent, "later", "later\n");
    git(&world.agent, &["push", "origin", "HEAD:main"]);
    let draft = world.hub.join("README");
    std::fs::write(&draft, "staged\n").unwrap();
    git(&world.hub, &["add", "README"]);
    std::fs::write(&draft, "unfinished\n").unwrap();
    let before = git(&world.hub, &["rev-parse", "HEAD"]);
    assert!(holds_push(&world.hub, "main", &push).await);
    assert_eq!(git(&world.hub, &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&world.hub, &["show", ":README"]), "staged");
    assert_eq!(std::fs::read_to_string(draft).unwrap(), "unfinished\n");
    assert!(!holds_push(&world.hub, "missing-target", &push).await);
}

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

/// A merge of main and `head` committed as the queue commits, pushed
/// onto `branch` from the queue's clone: what queues from before landing
/// main only left on a branch whose run didn't land. Its sha.
fn queue_merge_on_branch(world: &World, branch: &str, head: &str) -> String {
    let tree = format!("{head}^{{tree}}");
    let parents = ["-p", "origin/main", "-p", head];
    let message = format!("Merge {branch} through the merge queue");
    let output = git_command(&world.hub, &["commit-tree", &tree])
        .args(parents)
        .args(["-m", &message])
        .env("GIT_COMMITTER_NAME", "aura merge queue")
        .env("GIT_COMMITTER_EMAIL", "merge-queue@aura.local")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let merge = String::from_utf8(output.stdout).unwrap().trim().to_string();
    let spec = format!("{merge}:refs/heads/{branch}");
    git(&world.hub, &["push", "-q", "origin", &spec]);
    merge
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

/// A `gh` that refuses the credentials the way GitHub does, written so
/// that no other test's fork can hold it open ("Text file busy").
fn refusing_gh(dir: &std::path::Path) -> std::path::PathBuf {
    let gh = dir.join("gh");
    aura_core_types::test_support::write_executable(
        &gh,
        "#!/bin/sh\necho 'HTTP 401: Bad credentials (https://api.github.com/graphql)' >&2\nexit 1\n",
    ).unwrap();
    gh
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

#[tokio::test]
async fn a_head_an_older_queue_left_on_a_branch_is_not_queued() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    // A check of its own: without one, the inferred checks set no batch.
    let config = QueueConfig {
        test: Some("true".to_string()),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue_with_forge(&world, config, Arc::clone(&forge)).await;
    let first = agent_pushes(&world, "aura/first-rus1", "a.txt", "x\n");
    let first_head = first.push.head.clone();
    queue.enqueue(first).await.unwrap();
    queue
        .enqueue(agent_pushes(&world, "aura/second-rus1", "b.txt", "x\n"))
        .await
        .unwrap();
    // The second PR is closed while the batch is tested: the batch ends,
    // and the first branch is left as the agent pushed it.
    let closing = Arc::clone(&forge);
    forge.before_next_merge(move || closing.close(2));
    processor.process_step().await.unwrap();
    assert_eq!(
        forge.tip("aura/first-rus1").as_deref(),
        Some(first_head.as_str()),
        "the queue pushes nothing to a PR's branch"
    );
    // Queues from before landing main only left their merge on the branch.
    let left = queue_merge_on_branch(&world, "aura/first-rus1", &first_head);

    let report = scan(&queue, forge.as_ref(), "main", &owner).await.unwrap();

    assert_eq!(forge.tip("aura/first-rus1"), Some(left));
    assert!(report.queued.is_empty(), "{:?}", report.queued);
    assert!(
        report
            .skipped
            .iter()
            .any(|(_, why)| why == "its head is a commit the merge queue made"),
        "{:?}",
        report.skipped
    );
    let entries = queue.entries().await;
    let entry = entries
        .iter()
        .find(|entry| entry.branch == "aura/first-rus1")
        .unwrap();
    assert_eq!(entry.status, MergeStatus::Queued);
    assert_eq!(entry.head, first_head, "the entry keeps its own head");
    assert!(!entry.origin.found_on_github);
}
