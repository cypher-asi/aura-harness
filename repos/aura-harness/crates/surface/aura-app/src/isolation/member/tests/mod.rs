use super::*;
use aura_exec_tools::git_tool::{git_ship_impl, PushPolicy, PushTarget, ShipRequest};
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = crate::test_git::command()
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

fn has_git() -> bool {
    crate::test_git::command().arg("--version").output().is_ok()
}

/// A project repo with one commit on `main`, pushed to a bare origin,
/// and a data dir for the worktrees.
fn project() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    project_on("main")
}

/// [`project`] with `branch` as its only branch.
fn project_on(branch: &str) -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin.git");
    let repo = root.path().join("project");
    std::fs::create_dir_all(&repo).unwrap();
    git(
        root.path(),
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            branch,
            origin.to_str().unwrap(),
        ],
    );
    git(&repo, &["init", "-q", "-b", branch]);
    for (key, value) in [("user.name", "t"), ("user.email", "t@t")] {
        git(&repo, &["config", key, value]);
    }
    std::fs::create_dir_all(repo.join("app")).unwrap();
    std::fs::write(repo.join("app/README"), "hello\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "first"]);
    git(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(&repo, &["push", "-q", "origin", branch]);
    let data = root.path().join("data");
    (root, repo, origin, data)
}

fn ship(folder: &Path) -> aura_exec_tools::git_tool::Shipped {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(git_ship_impl(
            folder,
            ShipRequest {
                message: "my work",
                target: "main",
                push: PushTarget::default(),
                timeout: Duration::from_secs(20),
                push_policy: PushPolicy::single(Duration::from_secs(20)),
                task: None,
                credit: None,
            },
        ))
        .unwrap()
}

#[test]
fn two_members_ship_without_touching_each_others_files() {
    if !has_git() {
        return;
    }
    let (_root, repo, origin, data) = project();
    let mut folders = Vec::new();
    for (hex, def) in [("aaaa1111", "rust-engineer"), ("bbbb2222", "reviewer")] {
        let branch = member_branch(Some(def), hex);
        let folder = provision_member_worktree(&repo, &member_worktree_path(&data, hex), &branch)
            .unwrap()
            .unwrap();
        folders.push((folder, branch));
    }
    let [(a, a_branch), (b, b_branch)] = folders.as_slice() else {
        unreachable!()
    };
    assert_eq!(a_branch, "aura/rust-engineer-aaaa1111");
    assert_ne!(a, b);
    std::fs::write(a.join("a.txt"), "member a\n").unwrap();
    std::fs::write(b.join("b.txt"), "member b\n").unwrap();

    let shipped = ship(a);
    assert_eq!(&shipped.branch, a_branch);
    let files = git(&origin, &["ls-tree", "-r", "--name-only", a_branch]);
    assert!(
        files.contains("a.txt") && !files.contains("b.txt"),
        "{files}"
    );
    // B's work is where B left it, uncommitted, and the project folder
    // itself is untouched.
    assert_eq!(git(b, &["status", "--porcelain"]), "?? b.txt");
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");

    let shipped = ship(b);
    assert_eq!(&shipped.branch, b_branch);
    let files = git(&origin, &["ls-tree", "-r", "--name-only", b_branch]);
    assert!(
        files.contains("b.txt") && !files.contains("a.txt"),
        "{files}"
    );
}

#[test]
fn a_project_below_the_repos_top_maps_into_the_worktree() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    let worktree = member_worktree_path(&data, "cccc3333");
    let folder = provision_member_worktree(&repo.join("app"), &worktree, "aura/x-cccc3333")
        .unwrap()
        .unwrap();
    assert_eq!(folder, worktree.join("app"));
    assert!(folder.join("README").exists());
    // Again: the worktree is there already, and reused.
    let again = provision_member_worktree(&repo.join("app"), &worktree, "aura/x-cccc3333").unwrap();
    assert_eq!(again, Some(folder));
}

#[test]
fn a_new_member_starts_at_origins_target_not_the_shared_checkouts_branch() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    let shipped = git(&repo, &["rev-parse", "main"]);
    // Another member works in the shared checkout, on its own branch with
    // a commit origin doesn't have.
    git(&repo, &["checkout", "-q", "-b", "aura/older-member"]);
    std::fs::write(repo.join("theirs.txt"), "unpushed\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "their unpushed work"]);

    let worktree = member_worktree_path(&data, "ffff6666");
    let folder = provision_member_worktree(&repo, &worktree, "aura/new-ffff6666")
        .unwrap()
        .unwrap();
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), shipped);
    assert!(!folder.join("theirs.txt").exists());
    // It tracks nothing, so a plain push never goes to the target.
    let upstream = crate::test_git::command()
        .args(["rev-parse", "--abbrev-ref", "@{upstream}"])
        .current_dir(&folder)
        .output()
        .unwrap();
    assert!(!upstream.status.success());
}

#[test]
fn a_new_member_of_a_master_only_repo_starts_at_origin_master() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project_on("master");
    let shipped = git(&repo, &["rev-parse", "master"]);
    git(&repo, &["checkout", "-q", "-b", "aura/older-member"]);
    std::fs::write(repo.join("theirs.txt"), "unpushed\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "their unpushed work"]);
    let worktree = member_worktree_path(&data, "eeee5555");
    let folder = provision_member_worktree(&repo, &worktree, "aura/new-eeee5555")
        .unwrap()
        .unwrap();
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), shipped);
    assert!(!folder.join("theirs.txt").exists());
}

#[test]
fn a_repo_without_origin_starts_members_at_its_head() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    git(&repo, &["remote", "remove", "origin"]);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    let worktree = member_worktree_path(&data, "abab7777");
    let folder = provision_member_worktree(&repo, &worktree, "aura/x-abab7777")
        .unwrap()
        .unwrap();
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), head);
}

#[test]
fn a_repo_without_origin_starts_members_at_its_target_not_a_feature_head() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    git(&repo, &["remote", "remove", "origin"]);
    let target = git(&repo, &["rev-parse", "main"]);
    git(
        &repo,
        &["checkout", "-q", "-b", "aura/archive-finished-members"],
    );
    std::fs::write(repo.join("feature.txt"), "unlanded\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "feature work"]);

    let worktree = member_worktree_path(&data, "cdcd8888");
    let folder = provision_member_worktree(&repo, &worktree, "aura/reviewer-cdcd8888")
        .unwrap()
        .unwrap();
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), target);
    assert!(!folder.join("feature.txt").exists());
}

#[test]
fn a_folder_outside_git_gets_no_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let got = provision_member_worktree(dir.path(), &dir.path().join("w"), "aura/x").unwrap();
    assert_eq!(got, None);
}

#[test]
fn archiving_removes_a_clean_worktree_keeps_a_dirty_one_and_always_the_branch() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    let clean = member_worktree_path(&data, "dddd4444");
    let dirty = member_worktree_path(&data, "eeee5555");
    provision_member_worktree(&repo, &clean, "aura/a-dddd4444").unwrap();
    provision_member_worktree(&repo, &dirty, "aura/b-eeee5555").unwrap();
    std::fs::write(dirty.join("wip.txt"), "unsaved\n").unwrap();

    assert_eq!(remove_member_worktree(&clean).unwrap(), Removal::Removed);
    assert!(!clean.exists());
    assert_eq!(remove_member_worktree(&dirty).unwrap(), Removal::Kept);
    assert!(dirty.join("wip.txt").exists());
    assert_eq!(remove_member_worktree(&clean).unwrap(), Removal::Missing);
    let branches = git(&repo, &["branch", "--list", "aura/*"]);
    assert!(
        branches.contains("aura/a-dddd4444"),
        "the branch stays: {branches}"
    );

    // Restoring adds it back on its branch.
    provision_member_worktree(&repo, &clean, "aura/a-dddd4444").unwrap();
    assert_eq!(
        git(&clean, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "aura/a-dddd4444"
    );
}

#[test]
fn an_emptied_worktree_folder_is_made_a_worktree_again() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, data) = project();
    let worktree = member_worktree_path(&data, "a1a1a1a1");
    provision_member_worktree(&repo, &worktree, "aura/x-a1a1a1a1").unwrap();
    assert_eq!(remove_member_worktree(&worktree).unwrap(), Removal::Removed);
    // Viewing the archived member, or a sandbox, made the folder again.
    std::fs::create_dir_all(&worktree).unwrap();

    let folder = provision_member_worktree(&repo, &worktree, "aura/x-a1a1a1a1")
        .unwrap()
        .unwrap();
    assert_eq!(folder, worktree);
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "aura/x-a1a1a1a1"
    );
}

#[test]
fn a_worktree_that_lost_its_git_is_moved_aside_and_made_again() {
    if !has_git() {
        return;
    }
    let (_root, repo, _origin, _data) = project();
    // The app's data dir inside the user's checkout, as when it runs
    // from it: a member folder without `.git` resolves to the checkout.
    let data = repo.join("aura_data");
    let worktree = member_worktree_path(&data, "b2b2b2b2");
    provision_member_worktree(&repo, &worktree, "aura/x-b2b2b2b2").unwrap();
    std::fs::write(worktree.join("wip.txt"), "unsaved\n").unwrap();
    std::fs::remove_file(worktree.join(".git")).unwrap();
    let canonical_repo = repo.canonicalize().unwrap();
    assert_eq!(
        Path::new(&git(&worktree, &["rev-parse", "--show-toplevel"])),
        canonical_repo,
        "the bug: git reaches the user's checkout"
    );

    provision_member_worktree(&repo, &worktree, "aura/x-b2b2b2b2").unwrap();
    assert_eq!(
        Path::new(&git(&worktree, &["rev-parse", "--show-toplevel"])),
        worktree.canonicalize().unwrap()
    );
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "aura/x-b2b2b2b2"
    );
    // Its files were moved aside, not deleted.
    let aside: Vec<PathBuf> = std::fs::read_dir(data.join("worktrees"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains("b2b2b2b2.stray-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert!(aside[0].join("wip.txt").exists());
}

#[test]
fn the_shared_checkouts_are_the_project_folders_repository_tops() {
    if !has_git() {
        return;
    }
    let (root, repo, _origin, _data) = project();
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let app = repo.join("app");
    let tops = shared_checkouts([repo.as_path(), app.as_path(), outside.as_path()]);
    assert_eq!(tops, [repo.canonicalize().unwrap()]);
}

#[test]
fn a_member_worktree_root_is_its_first_folder_under_worktrees() {
    let data = Path::new("/data");
    let worktree = member_worktree_root(data, Path::new("/data/worktrees/abcd/app/src"));
    assert_eq!(worktree, Path::new("/data/worktrees/abcd"));
    let other = member_worktree_root(data, Path::new("/elsewhere/app"));
    assert_eq!(other, Path::new("/elsewhere/app"));
}

mod misplaced;
mod unborn;
