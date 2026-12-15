//! A cloud machine seeded with the hub's uncommitted work never commits it.

use super::*;
use crate::git_tool::git_commit_impl;

const T: Duration = Duration::from_secs(20);

/// A repo with `a.txt` committed, then seeded as old machines were: the
/// hub's edit of `a.txt` and its new `wip.txt` unpacked uncommitted, and
/// that starting point recorded at `refs/aura/base`.
async fn seeded_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "first\n").unwrap();
    git_commit_impl(dir.path(), "first", T).await.unwrap();
    std::fs::write(dir.path().join("a.txt"), "hub's half-done edit\n").unwrap();
    std::fs::write(dir.path().join("wip.txt"), "hub's work in progress\n").unwrap();
    // As the hub's `mark_base` does, with a scratch index.
    let idx = dir.path().join(".git/aura-base.index");
    let run = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .env("GIT_INDEX_FILE", &idx)
            .env("GIT_AUTHOR_NAME", "aura")
            .env("GIT_AUTHOR_EMAIL", "aura@localhost")
            .env("GIT_COMMITTER_NAME", "aura")
            .env("GIT_COMMITTER_EMAIL", "aura@localhost")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    run(&["read-tree", "HEAD"]);
    run(&["add", "-A"]);
    let tree = run(&["write-tree"]);
    let base = run(&[
        "commit-tree",
        &tree,
        "-p",
        "HEAD",
        "-m",
        "aura: hub working tree",
    ]);
    run(&["update-ref", "refs/aura/base", &base]);
    dir
}

async fn committed_files(dir: &Path) -> String {
    git(dir, &["show", "--name-only", "--format=", "HEAD"]).await
}

#[tokio::test]
async fn a_commit_leaves_the_seeded_hub_changes_out() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    std::fs::write(dir.path().join("mine.txt"), "the agent's work\n").unwrap();
    let sha = git_commit_impl(dir.path(), "agent work", T).await.unwrap();
    assert!(sha.is_some());
    assert_eq!(committed_files(dir.path()).await, "mine.txt");
    // The hub's work is still there, uncommitted.
    let left = git(dir.path(), &["status", "--porcelain"]).await;
    assert!(
        left.contains("M a.txt") && left.contains("?? wip.txt"),
        "{left}"
    );
}

#[tokio::test]
async fn only_seeded_changes_means_nothing_to_commit() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    assert_eq!(
        git_commit_impl(dir.path(), "nothing", T).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn editing_a_seeded_file_refuses_the_commit() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    let before = git(dir.path(), &["rev-parse", "HEAD"]).await;
    std::fs::write(dir.path().join("a.txt"), "hub's edit, then the agent's\n").unwrap();
    std::fs::write(dir.path().join("mine.txt"), "the agent's work\n").unwrap();
    let err = git_commit_impl(dir.path(), "mixed", T).await.unwrap_err();
    match &err {
        GitToolError::SeededHubChanges { files } => assert_eq!(files, &["a.txt".to_string()]),
        other => panic!("expected SeededHubChanges, got {other:?}"),
    }
    assert_eq!(
        git(dir.path(), &["rev-parse", "HEAD"]).await,
        before,
        "nothing committed"
    );
}

#[tokio::test]
async fn a_machine_placed_since_commits_as_before() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "x\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "y\n").unwrap();
    git_commit_impl(dir.path(), "both", T).await.unwrap();
    let files = committed_files(dir.path()).await;
    assert!(
        files.contains("a.txt") && files.contains("b.txt"),
        "{files}"
    );
}

/// Whether `dir` still has the seed recorded.
async fn has_seed(dir: &Path) -> bool {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "-q", "--verify", "refs/aura/base"])
        .current_dir(dir)
        .output()
        .unwrap();
    out.status.success()
}

/// Run `git args` in `dir`, as an agent does by hand.
fn by_hand(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn a_workspace_moved_to_a_newer_main_ships_its_own_files() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    // Stash the hub's work and take main's newer `a.txt`, as the agents
    // who moved to clean main did.
    by_hand(dir.path(), &["stash", "-u"]);
    std::fs::write(dir.path().join("a.txt"), "main's newer a\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "main's b\n").unwrap();
    by_hand(dir.path(), &["add", "-A"]);
    by_hand(dir.path(), &["commit", "-qm", "main moved on"]);

    std::fs::write(dir.path().join("mine.txt"), "the agent's work\n").unwrap();
    let sha = git_commit_impl(dir.path(), "agent work", T).await.unwrap();
    assert!(sha.is_some());
    assert_eq!(committed_files(dir.path()).await, "mine.txt");
}

#[tokio::test]
async fn a_stashed_seed_does_not_block_the_agents_own_edit_of_a_seeded_file() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    by_hand(dir.path(), &["stash", "-u"]);
    // Nothing of the hub's is left; the agent edits `a.txt` itself.
    std::fs::write(dir.path().join("a.txt"), "first\nthe agent's line\n").unwrap();
    std::fs::write(dir.path().join("mine.txt"), "the agent's work\n").unwrap();
    git_commit_impl(dir.path(), "agent work", T).await.unwrap();
    let files = committed_files(dir.path()).await;
    assert!(
        files.contains("a.txt") && files.contains("mine.txt"),
        "{files}"
    );
    assert!(has_seed(dir.path()).await, "still on its base: kept");
}

#[tokio::test]
async fn a_seed_still_applied_with_the_agents_edits_on_top_is_refused() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    // The hub's line stays; the agent adds one under it.
    std::fs::write(
        dir.path().join("a.txt"),
        "hub's half-done edit\nthe agent's line\n",
    )
    .unwrap();
    let err = git_commit_impl(dir.path(), "mixed", T).await.unwrap_err();
    assert!(
        matches!(&err, GitToolError::SeededHubChanges { files } if files == &["a.txt"]),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_workspace_off_its_seeds_base_retires_the_seed() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    by_hand(dir.path(), &["stash", "-u"]);
    // A branch that doesn't descend from the seed's base.
    by_hand(dir.path(), &["checkout", "-q", "--orphan", "fresh"]);
    by_hand(dir.path(), &["rm", "-rfq", "."]);
    std::fs::write(dir.path().join("a.txt"), "elsewhere\n").unwrap();
    std::fs::write(dir.path().join("wip.txt"), "mine now\n").unwrap();
    git_commit_impl(dir.path(), "fresh start", T).await.unwrap();
    let files = committed_files(dir.path()).await;
    assert!(
        files.contains("a.txt") && files.contains("wip.txt"),
        "{files}"
    );
    assert!(!has_seed(dir.path()).await, "retired");
}

#[tokio::test]
async fn a_workspace_whose_history_changed_every_seeded_file_retires_the_seed() {
    if !git_available() {
        return;
    }
    let dir = seeded_repo().await;
    by_hand(dir.path(), &["stash", "-u"]);
    std::fs::write(dir.path().join("a.txt"), "main's a\n").unwrap();
    std::fs::write(dir.path().join("wip.txt"), "main's wip\n").unwrap();
    by_hand(dir.path(), &["add", "-A"]);
    by_hand(dir.path(), &["commit", "-qm", "main took both"]);
    std::fs::write(dir.path().join("mine.txt"), "x\n").unwrap();
    git_commit_impl(dir.path(), "agent work", T).await.unwrap();
    assert!(!has_seed(dir.path()).await, "nothing of the seed is left");
}

#[tokio::test]
async fn an_empty_seed_is_retired_on_the_next_commit() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "x\n").unwrap();
    git_commit_impl(dir.path(), "first", T).await.unwrap();
    // As the hub recorded a machine seeded with no uncommitted work.
    by_hand(
        dir.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "aura: hub working tree",
        ],
    );
    by_hand(dir.path(), &["update-ref", "refs/aura/base", "HEAD"]);
    by_hand(dir.path(), &["reset", "-q", "--soft", "HEAD^"]);
    std::fs::write(dir.path().join("mine.txt"), "y\n").unwrap();
    git_commit_impl(dir.path(), "mine", T).await.unwrap();
    assert_eq!(committed_files(dir.path()).await, "mine.txt");
    assert!(!has_seed(dir.path()).await, "an empty seed guards nothing");
}
