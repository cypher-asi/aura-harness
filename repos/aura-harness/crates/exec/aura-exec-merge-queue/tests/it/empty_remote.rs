//! A remote with no branch yet: the queue creates `main` from the first
//! entry it lands, after that entry's own checks, and the next entry
//! lands on it as usual. The user's folder (the hub's repo, with no
//! commit) is never touched. A remote with another branch still holds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;

use aura_exec_merge_queue::start_commit::start_commit_blocking;
use aura_exec_merge_queue::HoldKind;

/// An empty bare origin, the user's folder (`hub`: `git init` with
/// `origin` and no commit, one untracked file) and an agent's clone.
fn empty_world() -> World {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin.git");
    let url = origin.to_str().unwrap();
    git(root.path(), &["init", "-q", "--bare", "-b", "main", url]);
    let hub = root.path().join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    git(&hub, &["init", "-q", "-b", "main"]);
    git(&hub, &["remote", "add", "origin", url]);
    std::fs::write(hub.join("notes.txt"), "mine\n").unwrap();
    let agent = root.path().join("agent");
    git(root.path(), &["clone", "-q", url, agent.to_str().unwrap()]);
    World {
        root,
        origin,
        hub,
        agent,
    }
}

/// The agent starts `branch` at `from` (the start commit when `None`),
/// commits `files`, pushes it; the push to queue.
fn push_from(
    world: &World,
    branch: &str,
    from: Option<&str>,
    files: &[(&str, &str)],
) -> MergeRequest {
    let start = match from {
        Some(from) => from.to_string(),
        None => start_commit_blocking(&world.agent).unwrap(),
    };
    git(&world.agent, &["checkout", "-q", "-B", branch, &start]);
    for (file, text) in files {
        let path = world.agent.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    git(&world.agent, &["add", "-A"]);
    git(&world.agent, &["commit", "-qm", branch]);
    let head = git(&world.agent, &["rev-parse", "HEAD"]);
    git(&world.agent, &["push", "-q", "origin", branch]);
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head,
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// A first entry whose config's test passes only with `a.txt`.
fn first_entry(world: &World, test: &str) -> MergeRequest {
    let config = format!("test = \"{test}\"\n");
    push_from(
        world,
        "aura/a-rus1",
        None,
        &[(".aura/merge-queue.toml", &config), ("a.txt", "a\n")],
    )
}

fn origin_branches(world: &World) -> String {
    git(
        &world.origin,
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    )
}

/// What of the user's folder must stay as it was.
fn folder_state(world: &World) -> (String, String, String) {
    let head = git(&world.hub, &["symbolic-ref", "HEAD"]);
    let branches = git(&world.hub, &["for-each-ref", "refs/heads"]);
    let status = git(&world.hub, &["status", "--porcelain"]);
    (head, branches, status)
}

#[tokio::test]
async fn the_first_entry_creates_main_and_the_next_lands_on_it() {
    if !has_git() {
        return;
    }
    let world = empty_world();
    let before = folder_state(&world);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = first_entry(&world, "test -f a.txt");
    let head = first.push.head.clone();
    queue.enqueue(first).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(detail.contains("created main on origin"), "{detail}");
    assert!(detail.contains("test passed"), "{detail}");
    assert_eq!(origin_main(&world), head, "main is the tested head");
    let runs = queue.recent_runs(5).await;
    assert!(runs[0].created_target, "{:?}", runs[0]);
    assert_eq!(runs[0].base, None);

    git(&world.agent, &["fetch", "-q", "origin"]);
    let second = push_from(
        &world,
        "aura/b-rus1",
        Some("origin/main"),
        &[("b.txt", "b\n")],
    );
    let second_head = second.push.head.clone();
    queue.enqueue(second).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(!detail.contains("created"), "{detail}");
    assert_eq!(origin_main(&world), second_head, "a fast-forward");
    let runs = queue.recent_runs(5).await;
    assert!(!runs[0].created_target);
    assert_eq!(runs[0].base.as_deref(), Some(head.as_str()));

    assert_eq!(
        folder_state(&world),
        before,
        "the user's folder is untouched"
    );
    let unborn = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .current_dir(&world.hub)
        .output()
        .unwrap();
    assert!(!unborn.status.success(), "the user's folder has no commit");
}

#[tokio::test]
async fn a_first_entry_that_fails_its_checks_creates_nothing() {
    if !has_git() {
        return;
    }
    let world = empty_world();
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    queue
        .enqueue(first_entry(&world, "test -f missing.txt"))
        .await
        .unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    assert_eq!(origin_branches(&world), "refs/heads/aura/a-rus1");
}

#[tokio::test]
async fn through_a_forge_the_first_entry_opens_no_pr_and_sets_the_default() {
    if !has_git() {
        return;
    }
    let world = empty_world();
    let forge = Arc::new(forge::FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let first = first_entry(&world, "test -f a.txt");
    let head = first.push.head.clone();
    queue.enqueue(first).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(done.pr, None);
    assert_eq!(forge.create_calls(), 0, "no PR: there is no base");
    assert_eq!(*forge.default_branches.lock().unwrap(), ["main"]);
    assert_eq!(origin_main(&world), head);
}

#[tokio::test]
async fn branch_intake_reads_the_heads_of_a_remote_with_no_target() {
    if !has_git() {
        return;
    }
    let world = empty_world();
    let request = first_entry(&world, "true");
    let head = request.push.head.clone();
    let facts = aura_exec_merge_queue::scan::branches::fetch_facts(
        &world.hub,
        "origin",
        "main",
        &[request],
        std::time::Duration::from_secs(30),
    )
    .await
    .unwrap();
    let found = facts.get(&head).expect("the head was read");
    assert!(!found.on_target, "nothing is on a target that isn't there");
}

#[tokio::test]
async fn a_remote_with_another_branch_holds_rather_than_create_main() {
    if !has_git() {
        return;
    }
    let world = empty_world();
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = first_entry(&world, "true");
    git(
        &world.agent,
        &["push", "-q", "origin", "aura/a-rus1:refs/heads/develop"],
    );
    queue.enqueue(first).await.unwrap();

    let back = processor.process_next().await.unwrap().unwrap();

    assert_eq!(back.status, MergeStatus::Queued, "{:?}", back.detail);
    let hold = queue.page(10).await.hold.expect("the queue holds");
    assert_eq!(hold.kind, HoldKind::Runner);
    assert!(hold.reason.contains("won't create it"), "{}", hold.reason);
    assert!(!origin_branches(&world).contains("refs/heads/main"));
}
