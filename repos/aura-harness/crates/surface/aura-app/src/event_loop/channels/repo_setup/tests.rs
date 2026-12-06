//! The repo set-up against real git: a bare repo in a tempdir stands in
//! for the remote.

use super::*;
use crate::local_git::tests::git;
use std::fs;
use tempfile::TempDir;

/// A bare repo holding one commit of `README.md`, as a remote; its URL
/// is its path.
fn remote(root: &TempDir, name: &str) -> String {
    let work = root.path().join(format!("{name}-work"));
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--quiet", "--initial-branch=main"]);
    fs::write(work.join("README.md"), name).unwrap();
    git(&work, &["add", "README.md"]);
    git(&work, &["commit", "--quiet", "-m", "first"]);
    let bare = root.path().join(format!("{name}.git"));
    git(
        root.path(),
        &[
            "clone",
            "--quiet",
            "--bare",
            work.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    bare.display().to_string()
}

/// An empty folder `name` under `root`.
fn folder(root: &TempDir, name: &str) -> PathBuf {
    let folder = root.path().join(name);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn existing(url: Option<&str>) -> ChannelRepoSetup {
    ChannelRepoSetup::Existing {
        url: url.map(str::to_string),
    }
}

fn origin_of(folder: &Path) -> String {
    git(folder, &["remote", "get-url", "origin"])
}

#[tokio::test]
async fn none_leaves_the_folder_untouched() {
    let root = TempDir::new().unwrap();
    let site = folder(&root, "site");
    let outcome = set_up(&site, &ChannelRepoSetup::None).await.unwrap();
    assert_eq!(outcome, RepoOutcome::Untouched);
    assert_eq!(outcome.summary(&site), None);
    assert_eq!(fs::read_dir(&site).unwrap().count(), 0);
}

#[tokio::test]
async fn an_existing_repo_is_cloned_into_an_empty_folder() {
    let root = TempDir::new().unwrap();
    let url = remote(&root, "site");
    let site = folder(&root, "site");
    let outcome = set_up(&site, &existing(Some(&url))).await.unwrap();
    assert_eq!(outcome, RepoOutcome::Cloned);
    assert_eq!(fs::read_to_string(site.join("README.md")).unwrap(), "site");
    assert_eq!(origin_of(&site), url);
}

#[tokio::test]
async fn a_checkout_of_the_same_repo_is_used_as_it_is() {
    let root = TempDir::new().unwrap();
    let url = remote(&root, "site");
    git(root.path(), &["clone", "--quiet", &url, "site"]);
    let inner = folder(&root, "site/app");
    for asked in [url.clone(), format!("{url}/")] {
        let outcome = set_up(&inner, &existing(Some(&asked))).await.unwrap();
        assert_eq!(outcome, RepoOutcome::UsedAsIs, "{asked}");
    }
}

#[tokio::test]
async fn a_checkout_with_no_origin_is_linked_and_fetched() {
    let root = TempDir::new().unwrap();
    let url = remote(&root, "site");
    let site = folder(&root, "site");
    git(&site, &["init", "--quiet"]);
    let outcome = set_up(&site, &existing(Some(&url))).await.unwrap();
    assert_eq!(outcome, RepoOutcome::Linked { warning: None });
    assert_eq!(origin_of(&site), url);
    git(
        &site,
        &["rev-parse", "--verify", "refs/remotes/origin/main"],
    );
}

#[tokio::test]
async fn a_checkout_of_another_repo_is_refused() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let other = remote(&root, "other");
    git(root.path(), &["clone", "--quiet", &site, "checkout"]);
    let checkout = root.path().join("checkout");
    let error = set_up(&checkout, &existing(Some(&other)))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("is a checkout of"), "{error}");
    assert!(error.contains(&other), "names the URL: {error}");
    assert_eq!(origin_of(&checkout), site, "left as it was");
}

#[tokio::test]
async fn a_folder_with_files_that_is_no_checkout_is_refused_untouched() {
    let root = TempDir::new().unwrap();
    let url = remote(&root, "site");
    let site = folder(&root, "site");
    fs::write(site.join("notes.txt"), "mine").unwrap();
    let error = set_up(&site, &existing(Some(&url)))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("has files"), "{error}");
    assert!(error.contains(&site.display().to_string()), "{error}");
    let names: Vec<_> = fs::read_dir(&site)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["notes.txt"]);
}

#[tokio::test]
async fn an_existing_repo_without_a_url_must_be_the_folders_own() {
    let root = TempDir::new().unwrap();
    let plain = folder(&root, "plain");
    let error = set_up(&plain, &existing(None))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("not in a git checkout"), "{error}");
    let repo = folder(&root, "repo");
    git(&repo, &["init", "--quiet"]);
    let outcome = set_up(&repo, &existing(None)).await.unwrap();
    assert_eq!(outcome, RepoOutcome::UsedAsIs);
}

#[tokio::test]
async fn a_new_repo_starts_on_main_with_one_commit() {
    let root = TempDir::new().unwrap();
    let site = folder(&root, "site");
    let outcome = set_up(&site, &ChannelRepoSetup::Init { origin: None })
        .await
        .unwrap();
    assert_eq!(outcome, RepoOutcome::Initialized { warning: None });
    assert_eq!(git(&site, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert_eq!(git(&site, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(git(&site, &["log", "-1", "--format=%s"]), INITIAL_COMMIT);
    assert!(git(&site, &["remote"]).is_empty(), "no origin");
}

#[tokio::test]
async fn a_new_repo_links_the_origin_it_is_given() {
    let root = TempDir::new().unwrap();
    let site = folder(&root, "site");
    let url = "https://github.com/acme/site.git";
    let setup = ChannelRepoSetup::Init {
        origin: Some(url.to_string()),
    };
    let outcome = set_up(&site, &setup).await.unwrap();
    assert!(matches!(
        outcome,
        RepoOutcome::Initialized { warning: None }
    ));
    assert_eq!(origin_of(&site), url);
}

#[tokio::test]
async fn a_new_repo_is_refused_inside_a_checkout() {
    let root = TempDir::new().unwrap();
    let repo = folder(&root, "repo");
    git(&repo, &["init", "--quiet"]);
    let inner = folder(&root, "repo/inner");
    let error = set_up(&inner, &ChannelRepoSetup::Init { origin: None })
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("choose Existing repo"), "{error}");
    assert!(!inner.join(".git").exists());
}

#[test]
fn urls_name_the_same_repo_by_github_slug_or_trimmed() {
    for (a, b, same) in [
        (
            "git@github.com:Acme/Site.git",
            "https://github.com/acme/site",
            true,
        ),
        ("https://github.com/acme/site.git", "acme/other", false),
        ("/srv/git/site.git", "/srv/git/site/", true),
        ("/srv/git/site", "/srv/git/other", false),
    ] {
        assert_eq!(same_repo(a, b), same, "{a} {b}");
    }
}
