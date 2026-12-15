//! Fresh placement from published commits and the bundle fallback.

use super::*;
use crate::test_git::git;

#[test]
fn only_clean_published_sources_skip_the_bundle() {
    let repo = tempfile::tempdir().expect("repo");
    let dir = repo.path();
    git(dir, &["init", "-q"]);
    git(dir, &["commit", "--allow-empty", "-qm", "published"]);
    let target = "refs/remotes/origin/main";
    git(dir, &["update-ref", target, "HEAD"]);
    let published = delta::head_commit(dir).expect("head");
    assert_eq!(published_head(dir, None), Some(published.clone()));

    git(dir, &["commit", "--allow-empty", "-qm", "local"]);
    assert_eq!(published_head(dir, None), None);
    assert_eq!(published_head(dir, Some(target)), Some(published.clone()));
    let packed = pack_project(dir, &published, None).expect("fallback");
    assert!(packed.bundle.is_some());
    assert_eq!(packed.head, delta::head_commit(dir).expect("local head"));

    git(dir, &["update-ref", target, "HEAD"]);
    std::fs::write(dir.join("draft"), "unfinished").expect("write");
    assert_eq!(published_head(dir, None), None);
    assert_eq!(published_head(dir, Some(target)), None);
}

#[cfg(unix)]
#[test]
fn a_moving_target_does_not_move_a_new_pin_but_an_agent_branch_resumes() {
    let root = tempfile::tempdir().expect("tempdir");
    let origin = root.path().join("origin");
    let machine = root.path().join("machine");
    git(root.path(), &["init", "-q", "origin"]);
    git(&origin, &["commit", "--allow-empty", "-qm", "snapshot"]);
    git(root.path(), &["clone", "-q", "origin", "machine"]);
    git(&origin, &["commit", "--allow-empty", "-qm", "published"]);
    let pin = delta::head_commit(&origin).expect("pin");
    let url = "https://github.com/example/project.git";
    let run = |script: &str| run_on(&machine, script);
    let fetch = workspace::pinned::fetch(url, &pin, false).expect("fetch");
    assert!(!run(&fetch).status.success(), "inaccessible origin");
    let rewrite = format!("url.{}.insteadOf", origin.display());
    git(&machine, &["config", &rewrite, url]);
    let fetched = run(&fetch);
    assert!(fetched.status.success(), "{fetched:?}");
    git(&origin, &["commit", "--allow-empty", "-qm", "moved"]);
    let start = workspace::start_pinned_branch(&BranchStart {
        branch: "aura/scout",
        head: &pin,
        target: "main",
        remote_url: Some(url),
        bundle: false,
        delta: false,
        clean: true,
    })
    .expect("start");
    let fresh = run(&start);
    assert!(fresh.status.success(), "{fresh:?}");
    assert_eq!(delta::head_commit(&machine).expect("head"), pin);
    assert_eq!(
        delta::resolve_commit(&machine, workspace::HUB_HEAD_REF),
        Some(pin.clone())
    );
    assert_eq!(
        delta::resolve_commit(&machine, "refs/aura/base^"),
        Some(pin)
    );

    git(&origin, &["checkout", "-qb", "aura/scout"]);
    git(&origin, &["commit", "--allow-empty", "-qm", "agent work"]);
    let resumed = run(&start);
    assert!(resumed.status.success(), "{resumed:?}");
    assert!(workspace::parse_resumed(&String::from_utf8_lossy(&resumed.stdout)).is_some());
    assert_eq!(
        delta::head_commit(&machine).expect("head"),
        delta::head_commit(&origin).expect("agent")
    );
}

#[test]
fn a_project_with_no_commit_packs_the_start_commit_and_nothing_else() {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    // Work in the folder stays on the hub: it is never compared or sent.
    std::fs::write(dir.path().join("draft.rs"), "fn draft() {}").expect("write");
    let start = delta::start_commit(dir.path()).expect("start commit");

    let packed = pack_project(dir.path(), &start, None).expect("pack");
    assert_eq!(packed.head, start);
    assert!(packed.bundle.is_none(), "the snapshot holds it already");
    assert_eq!(packed.changed, 0);

    // A clean start whose target the hub has never fetched does the same.
    let packed = pack_project(dir.path(), &start, Some("refs/remotes/origin/main")).expect("pack");
    assert_eq!((packed.head.as_str(), packed.changed), (start.as_str(), 0));
    assert!(packed.bundle.is_none());
}

#[test]
fn a_project_with_no_commit_bundles_the_start_commit_for_another_snapshot() {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    let other = "e91dfbe90eb7b51f7b0459ce0c829d439a150396";
    let packed = pack_project(dir.path(), other, None).expect("pack");
    assert_eq!(packed.head, delta::start_commit(dir.path()).expect("start"));
    let bundle = packed.bundle.expect("the start commit, bundled");
    assert!(bundle.starts_with(b"# v2 git bundle"));
}

#[cfg(unix)]
fn run_on(machine: &Path, script: &str) -> std::process::Output {
    std::process::Command::new("sh")
        .arg("-c")
        .arg(script.replace("/tmp/aura-pull.log", ".git/test-pull.log"))
        .env("AURA_WORKSPACE", machine)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .output()
        .expect("run script")
}
