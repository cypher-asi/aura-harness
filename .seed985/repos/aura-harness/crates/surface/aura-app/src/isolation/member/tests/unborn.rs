//! Members of a repository with no commit yet start at the start commit,
//! and the user's checkout stays on its unborn branch.

use super::*;
use aura_exec_merge_queue::start_commit::{start_commit_blocking, MESSAGE};

/// A fresh `git init -b main` repository with no commit, and a data dir.
fn unborn() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("project");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    let data = root.path().join("data");
    (root, repo, data)
}

/// Whether HEAD in `repo` names a commit.
fn head_is_born(repo: &Path) -> bool {
    crate::test_git::command()
        .args(["rev-parse", "-q", "--verify", "HEAD"])
        .current_dir(repo)
        .output()
        .unwrap()
        .status
        .success()
}

/// Provision member `hex`'s worktree for `folder`; the folder handed
/// out and the member's branch.
fn provision(folder: &Path, data: &Path, hex: &str) -> (PathBuf, String) {
    let branch = member_branch(Some("x"), hex);
    let got = provision_member_worktree(folder, &member_worktree_path(data, hex), &branch)
        .unwrap()
        .unwrap();
    (got, branch)
}

#[test]
fn members_of_a_repo_without_a_commit_start_at_the_start_commit() {
    if !has_git() {
        return;
    }
    let (_root, repo, data) = unborn();

    let (a, a_branch) = provision(&repo, &data, "aaaa0001");
    assert_eq!(a, member_worktree_path(&data, "aaaa0001"));
    assert_eq!(git(&a, &["rev-parse", "--abbrev-ref", "HEAD"]), a_branch);
    let start = git(&a, &["rev-parse", "HEAD"]);
    assert_eq!(git(&a, &["log", "-1", "--format=%s"]), MESSAGE);
    assert_eq!(
        git(&a, &["rev-list", "--max-parents=0", "HEAD"]),
        start,
        "a root commit"
    );
    assert_eq!(start, start_commit_blocking(&repo).unwrap());

    let (b, b_branch) = provision(&repo, &data, "bbbb0002");
    assert_eq!(git(&b, &["rev-parse", "HEAD"]), start, "one shared root");
    assert_eq!(git(&b, &["rev-parse", "--abbrev-ref", "HEAD"]), b_branch);

    // The user's checkout is still on its unborn main, untouched; the
    // only refs written are the members' branches.
    assert!(!head_is_born(&repo));
    assert_eq!(git(&repo, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
    let refs = git(&repo, &["for-each-ref", "--format=%(refname)"]);
    assert_eq!(
        refs,
        format!("refs/heads/{a_branch}\nrefs/heads/{b_branch}")
    );
}

#[test]
fn the_users_files_and_index_stay_as_they_were() {
    if !has_git() {
        return;
    }
    let (_root, repo, data) = unborn();
    std::fs::create_dir_all(repo.join("app")).unwrap();
    std::fs::write(repo.join("app/staged.txt"), "staged\n").unwrap();
    std::fs::write(repo.join("notes.txt"), "untracked\n").unwrap();
    git(&repo, &["add", "app/staged.txt"]);
    let before = git(&repo, &["status", "--porcelain"]);

    // The project is a folder below the top, which the start commit's
    // empty tree lacks: the member is still handed one that exists.
    let (folder, _) = provision(&repo.join("app"), &data, "cccc0003");
    let worktree = member_worktree_path(&data, "cccc0003");
    assert_eq!(folder, worktree.join("app"));
    assert!(folder.is_dir());
    assert!(!folder.join("staged.txt").exists());
    assert!(!worktree.join("notes.txt").exists());

    assert!(!head_is_born(&repo));
    assert_eq!(git(&repo, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(git(&repo, &["status", "--porcelain"]), before);
    assert_eq!(
        std::fs::read_to_string(repo.join("notes.txt")).unwrap(),
        "untracked\n"
    );
}

#[test]
fn a_repo_with_local_commits_and_an_empty_origin_starts_at_its_target() {
    if !has_git() {
        return;
    }
    let (root, repo, data) = unborn();
    let origin = root.path().join("origin.git");
    git(
        root.path(),
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            origin.to_str().unwrap(),
        ],
    );
    git(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    std::fs::write(repo.join("a.txt"), "local\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "local only"]);
    let main = git(&repo, &["rev-parse", "main"]);

    let (folder, _) = provision(&repo, &data, "dddd0004");
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), main);
    assert!(folder.join("a.txt").exists());
}
