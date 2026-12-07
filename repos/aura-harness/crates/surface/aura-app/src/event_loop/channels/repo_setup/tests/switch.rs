//! A checkout whose `origin` is not the repo asked for: a rename is
//! followed, another repo is switched to without losing anything, and a
//! checkout that can't be switched safely is refused untouched. Bare
//! repos in a tempdir stand in for the remotes; a mirror of one stands in
//! for the same repo under a new name.

use super::*;

/// The checkout `name` under `root`, cloned from `url`.
fn clone_of(root: &TempDir, url: &str, name: &str) -> PathBuf {
    git(root.path(), &["clone", "--quiet", url, name]);
    root.path().join(name)
}

/// The names of `checkout`'s remotes.
fn remotes(checkout: &Path) -> Vec<String> {
    let listed = git(checkout, &["remote"]);
    listed.lines().map(str::to_string).collect()
}

/// What `branch` tracks in `checkout`.
fn upstream(checkout: &Path, branch: &str) -> String {
    git(
        checkout,
        &[
            "rev-parse",
            "--abbrev-ref",
            &format!("{branch}@{{upstream}}"),
        ],
    )
}

/// Commit `text` as `README.md` in `checkout`, not pushed.
fn commit_locally(checkout: &Path, text: &str) {
    fs::write(checkout.join("README.md"), text).unwrap();
    git(checkout, &["commit", "--quiet", "-am", text]);
}

#[tokio::test]
async fn a_renamed_repo_gets_its_new_url_and_nothing_else_changes() {
    let root = TempDir::new().unwrap();
    let old = remote(&root, "zero-id");
    let new = root.path().join("zauth.git").display().to_string();
    git(root.path(), &["clone", "--quiet", "--mirror", &old, &new]);
    let checkout = clone_of(&root, &old, "checkout");
    fs::write(checkout.join("README.md"), "mine, not committed").unwrap();

    let outcome = set_up(&checkout, &existing(Some(&new))).await.unwrap();
    assert_eq!(
        outcome,
        RepoOutcome::Renamed {
            previous: old.clone(),
            warning: None
        }
    );
    assert_eq!(origin_of(&checkout), new);
    assert_eq!(remotes(&checkout), ["origin"]);
    assert_eq!(
        fs::read_to_string(checkout.join("README.md")).unwrap(),
        "mine, not committed"
    );
    let summary = outcome.summary(&checkout).unwrap();
    assert!(summary.contains("renamed"), "{summary}");
}

#[tokio::test]
async fn another_repo_is_switched_to_and_the_old_one_kept() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let other = remote(&root, "other");
    let checkout = clone_of(&root, &site, "checkout");
    commit_locally(&checkout, "unpushed");

    let outcome = set_up(&checkout, &existing(Some(&other))).await.unwrap();
    let RepoOutcome::Switched(switch) = &outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(switch.warning, None);
    assert_eq!(switch.kept_remote, "site");
    assert_eq!(switch.branch.as_deref(), Some("main"));
    assert_eq!(switch.kept_branch.as_deref(), Some("site-main"));

    assert_eq!(origin_of(&checkout), other);
    assert_eq!(git(&checkout, &["remote", "get-url", "site"]), site);
    assert_eq!(git(&checkout, &["branch", "--show-current"]), "main");
    assert_eq!(upstream(&checkout, "main"), "origin/main");
    assert_eq!(
        fs::read_to_string(checkout.join("README.md")).unwrap(),
        "other"
    );
    // The unpushed commit is kept, on the old branch under its new name.
    assert_eq!(
        git(&checkout, &["log", "-1", "--format=%s", "site-main"]),
        "unpushed"
    );
    assert_eq!(upstream(&checkout, "site-main"), "site/main");
    git(
        &checkout,
        &["rev-parse", "--verify", "refs/remotes/site/main"],
    );

    let summary = outcome.summary(&checkout).unwrap();
    assert!(summary.contains("Switched"), "{summary}");
    assert!(summary.contains("site-main"), "{summary}");
}

#[tokio::test]
async fn a_switch_numbers_a_remote_or_branch_name_already_taken() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let other = remote(&root, "other");
    let checkout = clone_of(&root, &site, "checkout");
    git(&checkout, &["remote", "add", "site", "/elsewhere/site.git"]);
    git(&checkout, &["branch", "site-2-main"]);

    let outcome = set_up(&checkout, &existing(Some(&other))).await.unwrap();
    let RepoOutcome::Switched(switch) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(switch.kept_remote, "site-2");
    assert_eq!(switch.kept_branch.as_deref(), Some("site-2-main-2"));
    assert_eq!(git(&checkout, &["remote", "get-url", "site-2"]), site);
    assert_eq!(
        git(&checkout, &["remote", "get-url", "site"]),
        "/elsewhere/site.git"
    );
}

/// A change left uncommitted in a checkout.
type Change = fn(&Path);

#[tokio::test]
async fn a_checkout_with_uncommitted_work_is_refused_untouched() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let other = remote(&root, "other");
    let changes: [(&str, fn(&Path)); 3] = [
        ("changed", |c| {
            fs::write(c.join("README.md"), "mine").unwrap()
        }),
        ("staged", |c| {
            fs::write(c.join("README.md"), "mine").unwrap();
            git(c, &["add", "README.md"]);
        }),
        ("untracked", |c| {
            fs::write(c.join("notes.txt"), "mine").unwrap()
        }),
    ];
    for (name, change) in changes {
        let checkout = clone_of(&root, &site, name);
        change(&checkout);
        let before = git(&checkout, &["status", "--porcelain"]);
        let error = set_up(&checkout, &existing(Some(&other)))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("uncommitted"), "{name}: {error}");
        assert!(error.contains("git stash"), "{name}: {error}");
        assert!(error.contains("Nothing was changed"), "{name}: {error}");
        assert_eq!(origin_of(&checkout), site, "{name}");
        assert_eq!(remotes(&checkout), ["origin"], "{name}");
        assert_eq!(git(&checkout, &["status", "--porcelain"]), before, "{name}");
    }
}

#[tokio::test]
async fn a_checkout_mid_merge_is_refused_untouched() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let other = remote(&root, "other");
    let checkout = clone_of(&root, &site, "checkout");
    let head = git(&checkout, &["rev-parse", "HEAD"]);
    fs::write(checkout.join(".git/MERGE_HEAD"), head).unwrap();
    let error = set_up(&checkout, &existing(Some(&other)))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("merge is under way"), "{error}");
    assert!(error.contains("git merge --abort"), "{error}");
    assert_eq!(origin_of(&checkout), site);
}

#[tokio::test]
async fn a_url_that_cannot_be_reached_is_refused_untouched() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let checkout = clone_of(&root, &site, "checkout");
    let missing = root.path().join("missing.git").display().to_string();
    let error = set_up(&checkout, &existing(Some(&missing)))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("can't be reached"), "{error}");
    assert!(error.contains(&missing), "{error}");
    assert!(error.contains("Nothing was changed"), "{error}");
    assert_eq!(origin_of(&checkout), site);
    assert_eq!(remotes(&checkout), ["origin"]);
}

#[tokio::test]
async fn an_empty_repo_is_switched_to_and_the_folder_stays_on_its_branch() {
    let root = TempDir::new().unwrap();
    let site = remote(&root, "site");
    let empty = root.path().join("empty.git");
    git(root.path(), &["init", "--quiet", "--bare", "empty.git"]);
    let empty = empty.display().to_string();
    let checkout = clone_of(&root, &site, "checkout");

    let outcome = set_up(&checkout, &existing(Some(&empty))).await.unwrap();
    let warning = outcome.warning().unwrap_or_default();
    assert!(warning.contains("no branches yet"), "{outcome:?}");
    assert_eq!(origin_of(&checkout), empty);
    assert_eq!(git(&checkout, &["remote", "get-url", "site"]), site);
    assert_eq!(git(&checkout, &["branch", "--show-current"]), "main");
    assert_eq!(
        fs::read_to_string(checkout.join("README.md")).unwrap(),
        "site"
    );
}
