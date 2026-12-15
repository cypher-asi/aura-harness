//! The snapshot builder's workspace scripts, run on real git repos.

use std::path::Path;

use super::*;
use crate::test_git::{command, git};

const SHA: &str = "e91dfbe90eb7b51f7b0459ce0c829d439a150396";
const UPSTREAM: &str = "refs/remotes/origin/main";

#[test]
fn only_plain_values_reach_a_snapshot_script() {
    assert!(clone_snapshot(SHA, Some("refs/heads/main")).is_err());
    assert!(clone_snapshot(SHA, Some("refs/remotes/origin/a'b")).is_err());
    assert!(update_snapshot(SHA, Some("refs/heads/main")).is_err());
    assert!(update_snapshot("HEAD; id", None).is_err());
    assert!(update_snapshot_in_place(SHA, Some("refs/remotes/origin/$(id)")).is_err());
    assert!(update_snapshot_in_place("HEAD; id", None).is_err());
}

/// `rev` in the repo at `dir`.
fn rev(dir: &Path, rev: &str) -> String {
    let out = command()
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", rev])
        .output()
        .expect("rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Commit `file` with `text` in `hub` and point its upstream there.
fn commit(hub: &Path, file: &str, text: &str) -> String {
    std::fs::write(hub.join(file), text).expect("write");
    git(hub, &["add", "-A"]);
    git(hub, &["commit", "-qm", text]);
    let head = rev(hub, "HEAD");
    git(hub, &["update-ref", UPSTREAM, &head]);
    head
}

/// Run `script` in workspace `ws`, its bundle at `bundle`.
fn run(script: &str, ws: &Path, bundle: &Path) {
    let script = script.replace(SNAPSHOT_BUNDLE, &bundle.display().to_string());
    let out = std::process::Command::new("sh")
        .args(["-c", &script])
        .env("AURA_WORKSPACE", ws)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("sh");
    assert!(
        out.status.success(),
        "{script}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A first commit in `hub`, cloned into workspace `ws` through
/// `bundle`, as a build on the base does; returns the commit.
fn cloned(hub: &Path, ws: &Path, bundle: &Path) -> String {
    git(hub, &["init", "-q"]);
    let first = commit(hub, "a.txt", "one");
    let path = bundle.display().to_string();
    git(hub, &["bundle", "create", "-q", &path, UPSTREAM]);
    run(
        &clone_snapshot(&first, Some(UPSTREAM)).expect("script"),
        ws,
        bundle,
    );
    first
}

#[test]
fn a_workspace_moves_on_with_only_the_new_commits_or_none() {
    let hub = tempfile::tempdir().expect("hub");
    let ws = tempfile::tempdir().expect("ws");
    let bundles = tempfile::tempdir().expect("bundles");
    let bundle = bundles.path().join("project.bundle");
    let first = cloned(hub.path(), ws.path(), &bundle);

    let second = commit(hub.path(), "a.txt", "two");
    let thin = crate::delta::bundle_since_rev(hub.path(), UPSTREAM, &first)
        .expect("bundle")
        .expect("one new commit");
    std::fs::write(&bundle, thin).expect("write");
    std::fs::create_dir_all(ws.path().join("target")).expect("mkdir");
    std::fs::write(ws.path().join("target/kept"), "built").expect("write");
    std::fs::write(ws.path().join("stray.txt"), "x").expect("write");
    run(
        &update_snapshot(&second, Some(UPSTREAM)).expect("script"),
        ws.path(),
        &bundle,
    );
    assert_eq!(rev(ws.path(), "HEAD"), second);
    assert_eq!(rev(ws.path(), UPSTREAM), second);
    assert!(ws.path().join("target/kept").is_file(), "build output kept");
    assert!(!ws.path().join("stray.txt").exists(), "untracked files go");
    assert!(
        crate::delta::bundle_since_rev(hub.path(), UPSTREAM, &second)
            .expect("bundle")
            .is_none()
    );

    run(
        &update_snapshot_in_place(&first, Some(UPSTREAM)).expect("script"),
        ws.path(),
        &bundle,
    );
    assert_eq!(rev(ws.path(), "HEAD"), first);
    assert_eq!(rev(ws.path(), UPSTREAM), first);
    assert_eq!(rev(ws.path(), HUB_HEAD_REF), first);
}
