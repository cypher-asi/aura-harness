//! The cloud build's rebuild takes a build slot, and is skipped when the
//! build was already made from the source tree as it is.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use aura_exec_tools::build_slots::BuildSlots;

use super::built_from::stamp_path;
use super::cloud_build::{run_script, CloudBuild};
use crate::test_git::git;

const BUILDS: &str = "printf new > \"$AURA_CLOUD_BINARY_OUT\"\n";

/// A clean repository whose `scripts/build.sh` is `script`, and its
/// `HEAD`.
fn source_tree(script: &str) -> (tempfile::TempDir, PathBuf, String) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.email", "t@t"]);
    git(dir.path(), &["config", "user.name", "t"]);
    let path = dir.path().join("scripts/build.sh");
    std::fs::create_dir_all(dir.path().join("scripts")).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&path, script).unwrap_or_else(|e| panic!("{e}"));
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "start"]);
    let head = crate::delta::head_commit(dir.path()).unwrap_or_else(|e| panic!("{e}"));
    (dir, path, head)
}

#[tokio::test]
async fn a_stale_build_made_from_this_source_tree_is_not_built_again() {
    let (_tree, script, head) = source_tree(BUILDS);
    let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let out = home.path().join("aura");
    std::fs::write(&out, b"old").unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(stamp_path(&out), &head).unwrap_or_else(|e| panic!("{e}"));

    let build = CloudBuild::new(Some(script.clone()));
    assert!(build.rebuild_if_stale(&out, SystemTime::UNIX_EPOCH));
    build.finished().await;
    assert_eq!(std::fs::read(&out).ok().as_deref(), Some(&b"old"[..]));

    // A base build that refused it gets a new one whatever the stamp says.
    let build = CloudBuild::new(Some(script));
    assert!(build.rebuild(&out));
    build.finished().await;
    assert_eq!(std::fs::read(&out).ok().as_deref(), Some(&b"new"[..]));
}

#[tokio::test]
async fn a_stale_build_from_another_commit_is_built_again() {
    let (_tree, script, _head) = source_tree(BUILDS);
    let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let out = home.path().join("aura");
    std::fs::write(&out, b"old").unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(stamp_path(&out), "0".repeat(40)).unwrap_or_else(|e| panic!("{e}"));

    let build = CloudBuild::new(Some(script));
    assert!(build.rebuild_if_stale(&out, SystemTime::UNIX_EPOCH));
    build.finished().await;
    assert_eq!(std::fs::read(&out).ok().as_deref(), Some(&b"new"[..]));
}

#[tokio::test]
async fn the_rebuild_waits_for_a_build_slot_and_runs_under_it() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let script = dir.path().join("build.sh");
    std::fs::write(
        &script,
        "printf '%s' \"$AURA_BUILD_SLOT\" > \"$AURA_CLOUD_BINARY_OUT\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let out = dir.path().join("aura");
    let slots = BuildSlots::new(dir.path().join("slots"), 1);
    let held = slots.try_acquire().unwrap_or_else(|e| panic!("{e}"));
    assert!(held.is_some());

    let run = run_script(&script, &out, Duration::from_secs(30), Some(&slots));
    tokio::pin!(run);
    let early = tokio::time::timeout(Duration::from_millis(200), &mut run).await;
    assert!(early.is_err(), "still waiting for the slot");
    assert!(!out.exists(), "not built without a slot");
    drop(held);
    assert_eq!(run.await, Ok(()));
    assert_eq!(std::fs::read_to_string(&out).ok().as_deref(), Some("1"));
    let free = slots.try_acquire().unwrap_or_else(|e| panic!("{e}"));
    assert!(free.is_some(), "freed with the build");
}
