#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::process::Command;

fn init(dir: &Path) {
    let out = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success());
}

fn refs(dir: &Path) -> String {
    let out = Command::new("git")
        .args(["for-each-ref"])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[tokio::test]
async fn the_start_commit_has_one_id_in_every_repo_and_writes_no_ref() {
    let one = tempfile::tempdir().unwrap();
    let two = tempfile::tempdir().unwrap();
    init(one.path());
    init(two.path());
    let first = start_commit(one.path()).await.unwrap();
    let second = start_commit_blocking(two.path()).unwrap();
    assert_eq!(first, second, "the same commit in two fresh repos");
    assert_eq!(first.len(), 40, "{first}");
    assert_eq!(start_commit(one.path()).await.unwrap(), first, "again");
    assert!(refs(one.path()).is_empty(), "no ref written");
    assert!(refs(two.path()).is_empty(), "no ref written");
}
