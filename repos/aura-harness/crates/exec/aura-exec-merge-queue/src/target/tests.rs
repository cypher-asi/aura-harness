#![allow(clippy::unwrap_used)]

use super::*;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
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
}

/// A repo on `branch` with one commit, holding `config` when given.
fn repo(branch: &str, config: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", branch]);
    std::fs::write(dir.path().join("README"), "x").unwrap();
    if let Some(config) = config {
        write_config(dir.path(), config);
    }
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "seed"]);
    dir
}

fn write_config(dir: &Path, text: &str) {
    std::fs::create_dir_all(dir.join(".aura")).unwrap();
    std::fs::write(dir.join(CONFIG_PATH), text).unwrap();
}

#[tokio::test]
async fn the_config_committed_on_main_names_the_target() {
    let dir = repo("main", Some("target = \"trunk\"\n"));
    assert_eq!(resolve_target(dir.path()).await, "trunk");
}

#[tokio::test]
async fn main_without_a_config_merges_into_main() {
    let dir = repo("main", None);
    assert_eq!(resolve_target(dir.path()).await, "main");
}

#[tokio::test]
async fn an_uncommitted_config_does_not_move_the_target() {
    let dir = repo("main", Some("target = \"trunk\"\n"));
    write_config(dir.path(), "target = \"elsewhere\"\n");
    assert_eq!(resolve_target(dir.path()).await, "trunk");
    let bare = repo("main", None);
    write_config(bare.path(), "target = \"elsewhere\"\n");
    assert_eq!(resolve_target(bare.path()).await, "main");
}

#[tokio::test]
async fn only_origin_main_is_read_when_there_is_no_local_main() {
    let origin = repo("main", Some("target = \"trunk\"\n"));
    let root = tempfile::tempdir().unwrap();
    let clone = root.path().join("clone");
    let url = origin.path().display().to_string();
    git(root.path(), &["clone", "-q", &url, "clone"]);
    git(&clone, &["checkout", "-q", "-b", "aura/work"]);
    git(&clone, &["branch", "-q", "-D", "main"]);
    assert_eq!(resolve_target(&clone).await, "trunk");
}

#[tokio::test]
async fn a_repo_without_main_reads_its_working_tree() {
    let dir = repo("trunk", Some("target = \"trunk\"\n"));
    assert_eq!(resolve_target(dir.path()).await, "trunk");
    let plain = repo("dev", None);
    assert_eq!(resolve_target(plain.path()).await, "main");
}

#[tokio::test]
async fn a_folder_that_is_no_repo_still_has_a_target() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(resolve_target(dir.path()).await, "main");
    write_config(dir.path(), "target = \"trunk\"\n");
    assert_eq!(resolve_target(dir.path()).await, "trunk");
}

/// A clone of `origin`, in a folder of its own.
fn clone(origin: &Path) -> (tempfile::TempDir, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let url = origin.display().to_string();
    git(root.path(), &["clone", "-q", &url, "clone"]);
    let clone = root.path().join("clone");
    (root, clone)
}

fn has_origin_head(dir: &Path) -> bool {
    Command::new("git")
        .args(["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])
        .current_dir(dir)
        .output()
        .unwrap()
        .status
        .success()
}

#[tokio::test]
async fn a_master_only_clone_merges_into_master_through_origin_head() {
    let origin = repo("master", None);
    let (_root, clone) = clone(origin.path());
    assert!(has_origin_head(&clone));
    let resolved = describe_target(&clone).await;
    assert_eq!(resolved.branch, "master");
    assert_eq!(resolved.source, TargetSource::RemoteDefault);
    assert_eq!(resolved.setting, None);
}

#[tokio::test]
async fn a_master_only_repo_without_origin_head_is_probed() {
    let origin = repo("master", None);
    let (_root, clone) = clone(origin.path());
    git(&clone, &["remote", "set-head", "origin", "-d"]);
    assert!(!has_origin_head(&clone));
    assert_eq!(resolve_target(&clone).await, "master");
    // No origin at all: the local branch.
    let local = repo("master", None);
    assert_eq!(resolve_target(local.path()).await, "master");
}

#[tokio::test]
async fn origin_head_wins_over_a_main_branch() {
    let origin = repo("main", None);
    git(origin.path(), &["checkout", "-q", "-b", "develop"]);
    let (_root, clone) = clone(origin.path());
    assert_eq!(resolve_target(&clone).await, "develop");
}

#[tokio::test]
async fn an_agent_branch_as_origins_default_is_never_the_target() {
    // GitHub makes the first branch pushed to an empty repo its default.
    let origin = repo("aura/first-rus1", None);
    let (_root, clone) = clone(origin.path());
    assert!(has_origin_head(&clone));
    let resolved = describe_target(&clone).await;
    assert_eq!(resolved.branch, "main");
    assert_eq!(resolved.source, TargetSource::Fallback);
}

#[tokio::test]
async fn the_setting_wins_over_the_committed_config() {
    let dir = repo("main", Some("target = \"trunk\"\n"));
    set_target_setting(dir.path(), Some(" release "))
        .await
        .unwrap();
    let resolved = describe_target(dir.path()).await;
    assert_eq!(resolved.branch, "release");
    assert_eq!(resolved.source, TargetSource::Setting);
    assert_eq!(resolved.setting.as_deref(), Some("release"));
}

#[tokio::test]
async fn the_config_is_read_as_committed_on_master() {
    let dir = repo("master", Some("target = \"trunk\"\n"));
    write_config(dir.path(), "target = \"elsewhere\"\n");
    let resolved = describe_target(dir.path()).await;
    assert_eq!(resolved.branch, "trunk");
    assert_eq!(resolved.source, TargetSource::RepoConfig);
}

#[tokio::test]
async fn a_bad_setting_is_refused_and_unsetting_detects_again() {
    let dir = repo("master", None);
    for bad in ["two words", "-x", "a..b", "x.lock", "", "   "] {
        let set = set_target_setting(dir.path(), Some(bad)).await;
        // An empty one unsets, which is fine; the others are refused.
        assert_eq!(set.is_ok(), bad.trim().is_empty(), "{bad:?}");
    }
    set_target_setting(dir.path(), Some("dev")).await.unwrap();
    assert_eq!(resolve_target(dir.path()).await, "dev");
    set_target_setting(dir.path(), None).await.unwrap();
    assert_eq!(resolve_target(dir.path()).await, "master");
    set_target_setting(dir.path(), None).await.unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    assert!(set_target_setting(elsewhere.path(), None).await.is_err());
    assert!(set_target_setting(elsewhere.path(), Some("dev"))
        .await
        .is_err());
}

#[tokio::test]
async fn a_setting_written_by_hand_that_is_no_branch_is_ignored() {
    let dir = repo("master", None);
    git(dir.path(), &["config", "aura.target", "not a branch"]);
    let resolved = describe_target(dir.path()).await;
    assert_eq!(resolved.branch, "master");
    assert_eq!(resolved.setting, None);
}

#[tokio::test]
async fn learning_the_remote_default_points_origin_head_at_it() {
    let origin = repo("master", None);
    let (_root, clone) = clone(origin.path());
    git(&clone, &["remote", "set-head", "origin", "-d"]);
    assert_eq!(
        learn_remote_default(&clone).await.as_deref(),
        Some("master")
    );
    assert!(has_origin_head(&clone));
    // A repo without origin learns nothing.
    let local = repo("master", None);
    assert_eq!(learn_remote_default(local.path()).await, None);
}

#[tokio::test]
async fn the_blocking_resolution_works_inside_a_runtime() {
    let origin = repo("master", None);
    let (_root, clone) = clone(origin.path());
    assert_eq!(resolve_target_blocking(&clone), "master");
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(resolve_target_blocking(dir.path()), "main");
}
