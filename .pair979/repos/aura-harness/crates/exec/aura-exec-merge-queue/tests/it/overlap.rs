//! Reading the files work in flight changes, with real git.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_merge_queue::overlap::{changed_files, worktree_work};
use aura_exec_merge_queue::{EntryId, MergeEntry, MergeStatus, Origin, RepoPaths};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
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
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) -> String {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", file]);
    git(dir, &["rev-parse", "HEAD"])
}

fn entry(branch: &str, head: &str, remote: Option<&str>) -> MergeEntry {
    MergeEntry {
        id: EntryId::from_seq(1),
        branch: branch.to_string(),
        head: head.to_string(),
        remote: remote.map(str::to_string),
        origin: Origin::default(),
        status: MergeStatus::Queued,
        enqueued_at: chrono::Utc::now(),
        pushed_at: None,
        started_at: None,
        finished_at: None,
        updated_at: None,
        attempts: 0,
        detail: None,
        merged: None,
        files: Vec::new(),
        commits: aura_exec_merge_queue::CommitLog::default(),
        commit_node: None,
        pr: None,
        failure: None,
        parked_at: None,
        superseded_by: None,
        tested_by: None,
        stages: Vec::new(),
        place: None,
    }
}

fn has_git() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// A repo on `main` with one commit, then `main` moved on with `m.rs`
/// after branch `aura/a` left it with `src/a.rs` and `docs/a.md`.
fn repo() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    commit(dir.path(), "README", "hi\n");
    git(dir.path(), &["checkout", "-q", "-b", "aura/a"]);
    commit(dir.path(), "src/a.rs", "a\n");
    let head = commit(dir.path(), "docs/a.md", "a\n");
    git(dir.path(), &["checkout", "-q", "main"]);
    commit(dir.path(), "m.rs", "m\n");
    (dir, head)
}

#[tokio::test]
async fn a_local_entry_changes_what_its_branch_added_since_it_left_the_target() {
    if !has_git() {
        return;
    }
    let (dir, head) = repo();
    let paths = RepoPaths::of(dir.path()).await.unwrap();
    let files = changed_files(&paths, "main", &entry("aura/a", &head, None), TIMEOUT)
        .await
        .unwrap();
    assert_eq!(files, ["docs/a.md", "src/a.rs"]);
}

#[tokio::test]
async fn a_remote_entry_is_read_from_the_remote_and_leaves_no_refs() {
    if !has_git() {
        return;
    }
    let (origin, head) = repo();
    let root = tempfile::tempdir().unwrap();
    let hub = root.path().join("hub");
    git(
        root.path(),
        &[
            "clone",
            "-q",
            "-b",
            "main",
            origin.path().to_str().unwrap(),
            hub.to_str().unwrap(),
        ],
    );
    // The hub's own main is behind origin's: the scan uses origin's.
    git(&hub, &["reset", "-q", "--hard", "HEAD~1"]);
    let paths = RepoPaths::of(&hub).await.unwrap();
    let files = changed_files(
        &paths,
        "main",
        &entry("aura/a", &head, Some("origin")),
        TIMEOUT,
    )
    .await
    .unwrap();
    assert_eq!(files, ["docs/a.md", "src/a.rs"]);
    let left = git(&hub, &["for-each-ref", "refs/aura-queue/"]);
    assert!(left.is_empty(), "{left}");
}

#[tokio::test]
async fn a_worktree_off_the_target_changes_its_commits_and_its_edits() {
    if !has_git() {
        return;
    }
    let (dir, _) = repo();
    assert_eq!(
        worktree_work(dir.path(), "main", TIMEOUT).await.unwrap(),
        None,
        "on the target"
    );
    git(dir.path(), &["checkout", "-q", "aura/a"]);
    std::fs::write(dir.path().join("README"), "edited\n").unwrap();
    let (branch, files) = worktree_work(dir.path(), "main", TIMEOUT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(branch, "aura/a");
    assert_eq!(files, ["README", "docs/a.md", "src/a.rs"]);
}

/// [`repo`] with `aura/a` having merged a `main` newer than the hub's own
/// `main`: `main` moved on with `n.rs` on another clone, and the branch
/// pulled it, while the hub's `refs/heads/main` stayed at `m.rs`.
fn branch_merged_a_newer_main() -> (tempfile::TempDir, String) {
    let (dir, _) = repo();
    git(dir.path(), &["checkout", "-q", "-b", "newer-main", "main"]);
    commit(dir.path(), "n.rs", "n\n");
    git(dir.path(), &["checkout", "-q", "aura/a"]);
    git(dir.path(), &["merge", "-q", "--no-edit", "newer-main"]);
    let head = git(dir.path(), &["rev-parse", "HEAD"]);
    git(dir.path(), &["branch", "-q", "-D", "newer-main"]);
    git(dir.path(), &["checkout", "-q", "main"]);
    (dir, head)
}

#[tokio::test]
async fn a_branch_that_merged_main_does_not_change_mains_files() {
    if !has_git() {
        return;
    }
    let (dir, head) = branch_merged_a_newer_main();
    let paths = RepoPaths::of(dir.path()).await.unwrap();
    let files = changed_files(&paths, "main", &entry("aura/a", &head, None), TIMEOUT)
        .await
        .unwrap();
    assert_eq!(
        files,
        ["docs/a.md", "src/a.rs"],
        "not m.rs or n.rs from main"
    );
}

#[tokio::test]
async fn a_real_overlap_is_still_reported_after_merging_main() {
    if !has_git() {
        return;
    }
    use aura_exec_merge_queue::overlap::{find, Work};
    let (dir, _) = branch_merged_a_newer_main();
    // The branch also changes a file main changed, after merging it.
    git(dir.path(), &["checkout", "-q", "aura/a"]);
    let head = commit(dir.path(), "n.rs", "mine\n");
    git(dir.path(), &["checkout", "-q", "main"]);
    let paths = RepoPaths::of(dir.path()).await.unwrap();
    let files = changed_files(&paths, "main", &entry("aura/a", &head, None), TIMEOUT)
        .await
        .unwrap();
    assert_eq!(files, ["docs/a.md", "n.rs", "src/a.rs"]);
    let work = |branch: &str, agent: &str, files: &[&str]| Work {
        entry: None,
        branch: branch.to_string(),
        agent: Some(agent.to_string()),
        agent_name: None,
        files: files.iter().map(|f| (*f).to_string()).collect(),
    };
    let ours = work(
        "aura/a",
        "a",
        &files.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let found = find(
        &ours,
        &[
            work("aura/b", "b", &["src/a.rs"]),
            work("aura/c", "c", &["m.rs"]),
        ],
        &aura_exec_merge_queue::UnionFiles::none(),
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].with.branch, "aura/b");
    assert_eq!(found[0].files, ["src/a.rs"]);
}

#[tokio::test]
async fn a_worktree_that_merged_main_does_not_change_mains_files() {
    if !has_git() {
        return;
    }
    let (dir, _) = branch_merged_a_newer_main();
    git(dir.path(), &["checkout", "-q", "aura/a"]);
    let (branch, files) = worktree_work(dir.path(), "main", TIMEOUT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(branch, "aura/a");
    assert_eq!(files, ["docs/a.md", "src/a.rs"]);
}

#[tokio::test]
async fn a_scan_lists_the_branchs_own_commits_newest_first_without_mains() {
    if !has_git() {
        return;
    }
    use aura_exec_merge_queue::overlap::scan_branch;
    let (dir, head) = branch_merged_a_newer_main();
    let paths = RepoPaths::of(dir.path()).await.unwrap();
    let scan = scan_branch(&paths, "main", &entry("aura/a", &head, None), TIMEOUT)
        .await
        .unwrap();
    assert_eq!(scan.files, ["docs/a.md", "src/a.rs"]);
    let subjects: Vec<&str> = (scan.commits.shown.iter())
        .map(|commit| commit.subject.as_str())
        .collect();
    assert_eq!(
        subjects,
        ["docs/a.md", "src/a.rs"],
        "not main's n.rs nor the merge"
    );
    assert_eq!(scan.commits.total, 2);
    assert!(scan
        .commits
        .shown
        .iter()
        .all(|commit| commit.sha.len() == 8));
}
