//! A project with no commit and no `origin` target builds from the start
//! commit, and writes no ref of its own for it.

use super::*;
use aura_exec_merge_queue::start_commit::start_commit_blocking;

/// `git -C dir args`'s trimmed output, isolated as [`sh`] is.
fn out(dir: &Path, args: &[&str]) -> String {
    let output = crate::test_git::command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn fresh() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    sh(dir.path(), &["init", "-q"]);
    dir
}

#[test]
fn a_project_with_no_commit_builds_from_the_start_commit_without_a_ref() {
    let dir = fresh();
    let other = fresh();
    let source = build_source(dir.path(), "main").expect("source");
    let start = start_commit_blocking(other.path()).expect("start commit");
    assert_eq!(source.commit, start, "one start commit in every repo");
    assert_eq!(source.upstream, None);
    assert!(source.start);
    let note = source.note.expect("a warning");
    assert!(note.contains("no commit yet"), "{note}");
    assert!(note.contains("start commit"), "{note}");
    assert!(note.contains("merge queue creates origin/main"), "{note}");
    assert_eq!(out(dir.path(), &["for-each-ref"]), "", "no ref written");
    assert!(head_commit(dir.path()).is_err(), "HEAD is still unborn");
}

#[test]
fn the_start_commit_bundle_clones_as_a_snapshot_builder_does() {
    let dir = fresh();
    let source = build_source(dir.path(), "main").expect("source");
    let history = bundle_source(dir.path(), &source).expect("bundle");
    assert_eq!(
        (history.commit.as_str(), history.upstream),
        (source.commit.as_str(), None)
    );
    assert_eq!(out(dir.path(), &["for-each-ref"]), "", "no ref written");

    // The pieces of `crate::workspace::clone_snapshot`'s script.
    let root = tempfile::tempdir().expect("tempdir");
    let path = root.path().join("project.bundle");
    std::fs::write(&path, &history.bytes).expect("write");
    let machine = root.path().join("machine");
    std::fs::create_dir(&machine).expect("mkdir");
    let path = path.display().to_string();
    sh(&machine, &["clone", "-q", "--no-checkout", &path, "."]);
    sh(&machine, &["remote", "remove", "origin"]);
    sh(&machine, &["checkout", "-q", "--detach", &history.commit]);
    assert_eq!(out(&machine, &["rev-parse", "HEAD"]), history.commit);
}

#[test]
fn a_missing_target_says_the_merge_queue_creates_it() {
    let dir = repo();
    let origin = tempfile::tempdir().expect("tempdir");
    sh(origin.path(), &["init", "-q", "--bare"]);
    let url = origin.path().display().to_string();
    sh(dir.path(), &["remote", "add", "origin", &url]);
    let source = build_source(dir.path(), "main").expect("source");
    assert_eq!(source.commit, head_commit(dir.path()).expect("head"));
    assert!(!source.start);
    let note = source.note.expect("a warning");
    assert!(note.contains("there is no origin/main yet"), "{note}");
    assert!(note.contains("merge queue creates it"), "{note}");
    assert!(note.contains("building from the hub's HEAD"), "{note}");
}
