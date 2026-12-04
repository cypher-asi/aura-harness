//! Worktree paths from a relative data directory, and member worktrees
//! an older build had git make in the wrong folder.

use super::*;

/// The `branch` lines of the repository at `repo`'s registered worktrees
/// that check out `branch`.
fn checked_out(repo: &Path, branch: &str) -> usize {
    let head = format!("branch refs/heads/{branch}");
    git(repo, &["worktree", "list", "--porcelain"])
        .lines()
        .filter(|line| *line == head)
        .count()
}

#[test]
fn a_relative_path_is_taken_from_the_base_without_dots() {
    let base = Path::new("/launch/dir");
    assert_eq!(
        absolute_in(base, Path::new("./aura_data/worktrees/ab")),
        Path::new("/launch/dir/aura_data/worktrees/ab")
    );
    assert_eq!(
        absolute_in(base, Path::new("/elsewhere/./data")),
        Path::new("/elsewhere/data")
    );
}

/// The app runs in a folder below the repository's top (as the harness
/// runs from `repos/aura-harness`) with a relative data dir: the
/// worktree is made under the app's folder, where the app looks, and
/// never under the repository's top, where git runs.
#[test]
fn a_relative_data_dir_puts_the_worktree_under_the_apps_folder() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, _data) = project();
    let app_dir = repo.join("app");
    let worktree = member_worktree_path(Path::new("./aura_data"), "c3c3c3c3");

    let folder = provision_member_worktree_from(&app_dir, &repo, &worktree, "aura/x-c3c3c3c3")
        .unwrap()
        .unwrap();

    let expected = app_dir.join("aura_data/worktrees/c3c3c3c3");
    assert_eq!(folder, expected);
    assert!(folder.is_absolute());
    assert_eq!(
        Path::new(&git(&folder, &["rev-parse", "--show-toplevel"])),
        expected.canonicalize().unwrap(),
        "a checkout of its own"
    );
    assert!(
        !repo.join("aura_data").exists(),
        "nothing is made under the repository's top"
    );
}

/// An older build had git make a member's worktree under the
/// repository's top while the app stored, and wrote files to, a folder
/// under its own: repairing the member moves the real worktree to its
/// folder, committed and uncommitted work and all, with the files the
/// app wrote moved aside.
#[test]
fn a_worktree_made_in_the_wrong_folder_is_moved_to_the_members() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, _data) = project();
    let app_dir = repo.join("app");
    let branch = "aura/x-d4d4d4d4";
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            branch,
            "aura_data/worktrees/d4d4d4d4",
        ],
    );
    let misplaced = repo.join("aura_data/worktrees/d4d4d4d4");
    std::fs::write(misplaced.join("done.txt"), "shipped work\n").unwrap();
    git(&misplaced, &["add", "-A"]);
    git(&misplaced, &["commit", "-qm", "done"]);
    // The member then started a task, on a branch of its own.
    git(&misplaced, &["checkout", "-q", "-b", "aura/some-task"]);
    std::fs::write(misplaced.join("wip.txt"), "unsaved\n").unwrap();
    let worktree = app_dir.join("aura_data/worktrees/d4d4d4d4");
    std::fs::create_dir_all(worktree.join(".aura")).unwrap();
    std::fs::write(worktree.join(".aura/plan.md"), "a plan\n").unwrap();

    let folder = provision_member_worktree_from(&app_dir, &repo, &worktree, branch)
        .unwrap()
        .unwrap();

    assert_eq!(folder, worktree);
    assert!(!misplaced.exists(), "moved, not copied");
    assert_eq!(
        Path::new(&git(&worktree, &["rev-parse", "--show-toplevel"])),
        worktree.canonicalize().unwrap()
    );
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "aura/some-task"
    );
    assert!(worktree.join("done.txt").exists());
    assert_eq!(git(&worktree, &["status", "--porcelain"]), "?? wip.txt");
    assert_eq!(checked_out(&repo, "aura/some-task"), 1);
    let aside: Vec<PathBuf> = std::fs::read_dir(app_dir.join("aura_data/worktrees"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains("d4d4d4d4.stray-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert!(aside[0].join(".aura/plan.md").exists());
}

/// The member's branch held by a worktree that is not the member's (the
/// user checked it out in their own checkout) fails the repair, and
/// nothing is moved.
#[test]
fn a_branch_checked_out_in_the_users_checkout_is_left_alone() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    let branch = "aura/x-e5e5e5e5";
    git(&repo, &["checkout", "-q", "-b", branch]);
    let worktree = member_worktree_path(&data, "e5e5e5e5");

    let err = provision_member_worktree(&repo, &worktree, branch).unwrap_err();

    assert!(
        matches!(&err, IsolationError::Git(message) if message.contains(branch)),
        "{err}"
    );
    assert!(!worktree.join(".git").exists());
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
        branch,
        "the user's checkout is as it was"
    );
}
