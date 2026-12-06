//! The first ship of an empty repo ([`super::super::first_ship`]): work
//! made on `main` while `origin` has no `main` ships from the agent's own
//! branch, and the merge queue makes it `origin/main`. Once `origin` has
//! `main`, shipping or pushing it is refused as before.

use super::*;
use crate::git_tool::{git_ship_impl, CheckoutGuard, GitShipTool, ShipRequest};
use crate::sandbox::Sandbox;
use crate::ToolConfig;
use aura_exec_merge_queue::start_commit::start_commit_blocking;
use aura_exec_merge_queue::{
    GitIntegrator, Limits, MergeQueue, MergeRequest, MergeStatus, Origin, QueueConfig, RepoPaths,
};
use std::sync::Arc;

fn request<'a>(message: &'a str, task: Option<&'a str>) -> ShipRequest<'a> {
    ShipRequest {
        message,
        target: "main",
        push: PushTarget::default(),
        timeout: Duration::from_secs(20),
        push_policy: PushPolicy::single(Duration::from_secs(20)),
        task,
        credit: None,
    }
}

/// [`empty_origin_clone`] on an unborn `main`, whatever git's default
/// branch name is.
async fn unborn_main() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let (parent, repo, origin) = empty_origin_clone().await;
    git(&repo, &["symbolic-ref", "HEAD", "refs/heads/main"]).await;
    (parent, repo, origin)
}

/// The branches `origin` has, one `refs/heads/...` per line.
async fn origin_branches(origin: &Path) -> String {
    git(
        origin,
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    )
    .await
}

/// Land the branch a ship pushed through a merge queue run from a hub
/// folder of its own (`git init`, `origin`, no commit), as the hub does.
async fn land(parent: &Path, origin: &Path, branch: &str, head: &str) {
    let hub = parent.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    git(&hub, &["init", "-q", "-b", "main"]).await;
    git(
        &hub,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    )
    .await;
    let repo = RepoPaths::of(&hub)
        .await
        .unwrap()
        .with_work_root(&parent.join("work"));
    let integrator = Arc::new(GitIntegrator::new(
        repo.clone(),
        QueueConfig::unchecked("main"),
    ));
    let queue = MergeQueue::open(repo, integrator, Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    queue
        .enqueue(MergeRequest {
            push: aura_exec_merge_queue::QueuedPush {
                branch: branch.to_string(),
                head: head.to_string(),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        })
        .await
        .unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
}

#[tokio::test]
async fn an_initial_commit_on_main_of_an_empty_origin_becomes_origin_main() {
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = unborn_main().await;
    std::fs::write(repo.join("readme.txt"), "first\n").unwrap();
    let initial = git_commit_impl(&repo, "initial commit", Duration::from_secs(10))
        .await
        .unwrap()
        .expect("committed on main");
    std::fs::write(repo.join("more.txt"), "more\n").unwrap();

    let shipped = git_ship_impl(&repo, request("more", Some("bootstrap")))
        .await
        .unwrap();

    assert_eq!(shipped.branch, "aura/bootstrap-agent");
    assert!(shipped.pulled.starts_with("skipped"), "{}", shipped.pulled);
    assert_eq!(
        origin_branches(&origin).await,
        "refs/heads/aura/bootstrap-agent",
        "the agent pushed its own branch only, never main"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]).await, "");

    land(parent.path(), &origin, &shipped.branch, &shipped.head).await;

    assert_eq!(git(&origin, &["rev-parse", "main"]).await, shipped.head);
    git(&origin, &["merge-base", "--is-ancestor", &initial, "main"]).await;
    let files = git(&origin, &["ls-tree", "--name-only", "main"]).await;
    assert!(
        files.contains("readme.txt") && files.contains("more.txt"),
        "{files}"
    );
}

#[tokio::test]
async fn an_unborn_main_with_only_uncommitted_work_ships_from_the_start_commit() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = unborn_main().await;
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    git(&repo, &["add", "a.txt"]).await;
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();

    let shipped = git_ship_impl(&repo, request("first", None)).await.unwrap();

    assert_eq!(shipped.branch, "aura/first-commit-agent");
    let root = git(&origin, &["rev-list", "--max-parents=0", &shipped.head]).await;
    assert_eq!(root, start_commit_blocking(&repo).unwrap());
    let files = git(&origin, &["ls-tree", "--name-only", &shipped.head]).await;
    assert_eq!(files, "a.txt\nb.txt");
    assert_eq!(
        origin_branches(&origin).await,
        "refs/heads/aura/first-commit-agent"
    );
}

#[tokio::test]
async fn a_pinned_machine_moves_to_a_branch_with_its_own_code() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = unborn_main().await;
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    let mut pinned = request("first", Some("set up"));
    pinned.push.only_branch = Some("aura/zer0-start-eng33");

    let shipped = git_ship_impl(&repo, pinned).await.unwrap();

    assert_eq!(shipped.branch, "aura/set-up-eng33");
    assert_eq!(
        origin_branches(&origin).await,
        "refs/heads/aura/set-up-eng33"
    );
}

/// A repo on `branch`, whose origin has `main` at its one commit.
async fn origin_with_main(branch: &str) -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let (parent, repo, origin) = repo_with_bare_origin().await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["checkout", "-q", "-B", branch]).await;
    (parent, repo, origin)
}

#[tokio::test]
async fn once_origin_has_main_shipping_or_pushing_it_is_refused() {
    if !git_available() {
        return;
    }
    for branch in ["main", "master"] {
        let (_parent, repo, origin) = origin_with_main(branch).await;
        let before = git(&origin, &["rev-parse", "main"]).await;
        std::fs::write(repo.join("c.txt"), b"c").unwrap();

        let err = git_ship_impl(&repo, request("on main", None))
            .await
            .unwrap_err();
        assert!(
            matches!(&err, GitToolError::ProtectedBranch { branch: refused } if refused == branch),
            "{branch}: {err:?}"
        );
        assert!(err.to_string().contains("merge queue"));

        let guarded = ToolConfig {
            checkout_guard: Some(CheckoutGuard::default()),
            ..ToolConfig::default()
        };
        let ctx = ToolContext::new(Sandbox::new(&repo).unwrap(), guarded);
        let err = GitShipTool
            .execute(&ctx, serde_json::json!({"message": "on main"}))
            .await
            .unwrap_err();
        assert!(
            err.to_string()
                .contains("only changes through the merge queue"),
            "{branch}: {err}"
        );

        let err = git_push_impl(
            &repo,
            to_branch("main"),
            PushPolicy::single(Duration::from_secs(5)),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, GitToolError::ProtectedBranch { .. }),
            "{err:?}"
        );

        assert_eq!(git(&repo, &["status", "--porcelain"]).await, "?? c.txt");
        assert_eq!(
            git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
            branch
        );
        assert_eq!(git(&origin, &["rev-parse", "main"]).await, before);
        assert_eq!(origin_branches(&origin).await, "refs/heads/main");
    }
}

#[tokio::test]
async fn without_origin_shipping_from_main_is_refused() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    git(dir.path(), &["symbolic-ref", "HEAD", "refs/heads/main"]).await;
    std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
    git_commit_impl(dir.path(), "seed", Duration::from_secs(10))
        .await
        .unwrap();
    std::fs::write(dir.path().join("b.txt"), b"b").unwrap();
    let err = git_ship_impl(dir.path(), request("local", None))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, GitToolError::ProtectedBranch { branch } if branch == "main"),
        "{err:?}"
    );
}
