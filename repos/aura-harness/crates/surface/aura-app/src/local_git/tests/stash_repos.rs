//! Selective stash must round-trip both versions of a partially staged file.

use super::{git, read, world, write, World};
use crate::local_git::stash::stash;

// Keep an older stash: an unchanged refs/stash is not evidence of success.
fn fixture() -> World {
    let w = world();
    let dir = &w.clone;
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    w.commit_locally("other.txt", "base\n");
    write(dir, "a.txt", "old stash\n");
    git(dir, &["stash", "push", "-qm", "earlier work"]);
    write(dir, "other.txt", "unrelated edit\n");
    write(dir, "loose.txt", "untracked work\n");
    w
}

fn edit_selected(w: &World) {
    write(&w.clone, "a.txt", "indexed\n");
    git(&w.clone, &["add", "--", "a.txt"]);
    write(&w.clone, "a.txt", "working copy\n");
}

// Compare logical index entries rather than the index file's stat cache.
fn state(w: &World) -> Vec<String> {
    let dir = &w.clone;
    vec![
        w.tip("HEAD"),
        w.head_branch(),
        git(dir, &["stash", "list", "--format=%H"]),
        git(dir, &["ls-files", "--stage"]),
        git(dir, &["diff", "--binary", "--no-ext-diff"]),
        git(dir, &["ls-files", "--others", "--exclude-standard"]),
        read(dir, "loose.txt"),
    ]
}

async fn refused(w: &World, paths: &[&str]) {
    let before = state(w);
    let selected: Vec<_> = paths.iter().map(|s| s.to_string()).collect();
    let result = stash(&w.repo(), &selected).await;
    assert!(result.is_err(), "accepted {paths:?}: {result:?}");
    assert_eq!(state(w), before, "refusal changed state for {paths:?}");
}

#[tokio::test]
async fn reported_stash_restores_index_and_worktree_without_touching_other_work() {
    let w = fixture();
    let dir = &w.clone;
    let old = w.tip("refs/stash");
    let head = w.tip("HEAD");
    edit_selected(&w);
    let message = stash(&w.repo(), &["a.txt".into()]).await.unwrap();
    let hash = w.tip("refs/stash");
    assert_ne!(hash, old);
    assert!(
        message.contains(&format!("git stash apply --index {hash}")),
        "{message}"
    );
    assert_eq!(git(dir, &["show", ":a.txt"]), "one");
    assert_eq!(read(dir, "a.txt"), "one\n");
    let preserved = || {
        assert_eq!(w.tip("HEAD"), head);
        assert_eq!(
            git(dir, &["stash", "list", "--format=%H"]),
            format!("{hash}\n{old}")
        );
        assert_eq!(git(dir, &["show", ":other.txt"]), "base");
        assert_eq!(read(dir, "other.txt"), "unrelated edit\n");
        assert_eq!(
            git(dir, &["ls-files", "--others", "--exclude-standard"]),
            "loose.txt"
        );
        assert_eq!(read(dir, "loose.txt"), "untracked work\n");
    };
    preserved();
    git(dir, &["stash", "apply", "--index", &hash]);
    assert_eq!(git(dir, &["show", ":a.txt"]), "indexed");
    assert_eq!(read(dir, "a.txt"), "working copy\n");
    preserved();
}

#[tokio::test]
async fn unrelated_staged_work_blocks_stash() {
    let w = fixture();
    edit_selected(&w);
    git(&w.clone, &["add", "--", "other.txt"]);
    refused(&w, &["a.txt"]).await;
}

#[tokio::test]
async fn untracked_selection_blocks_whole_request() {
    let w = fixture();
    edit_selected(&w);
    refused(&w, &["a.txt", "loose.txt"]).await;
}

#[tokio::test]
async fn unsafe_selections_do_not_stash_even_the_valid_path() {
    let w = fixture();
    edit_selected(&w);
    let absolute = w.clone.join("a.txt");
    for path in [
        "../clone/a.txt",
        absolute.to_str().unwrap(),
        ".git/config",
        ".",
        "*.txt",
    ] {
        refused(&w, &["a.txt", path]).await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn tracked_symlink_is_not_a_regular_file() {
    use std::os::unix::fs::symlink;
    let w = fixture();
    let link = w.clone.join("link");
    symlink("a.txt", &link).unwrap();
    git(&w.clone, &["add", "--", "link"]);
    git(&w.clone, &["commit", "-qm", "track link"]);
    std::fs::remove_file(&link).unwrap();
    symlink("other.txt", &link).unwrap();
    refused(&w, &["link"]).await;
}

#[tokio::test]
async fn clean_selection_does_not_report_preexisting_stash() {
    let w = fixture();
    refused(&w, &["a.txt"]).await;
}

#[tokio::test]
async fn existing_index_lock_is_left_in_place() {
    let w = fixture();
    edit_selected(&w);
    write(&w.clone, ".git/index.lock", "other writer\n");
    refused(&w, &["a.txt"]).await;
    assert_eq!(read(&w.clone, ".git/index.lock"), "other writer\n");
}

#[tokio::test]
async fn channel_project_in_a_linked_worktree_stashes_there_only() {
    let w = fixture();
    let linked = w.clone.with_file_name("linked");
    git(
        &w.clone,
        &["worktree", "add", "--detach", linked.to_str().unwrap()],
    );
    write(&w.clone, "a.txt", "not selected here\n");
    write(&linked, "a.txt", "selected here\n");
    write(&linked, "other.txt", "selected too\n");
    let folder = linked.join("project");
    std::fs::create_dir(&folder).unwrap();
    let reply = crate::local_git::stash::channel_stash(
        &w.repo(),
        &folder,
        &["a.txt".into(), "other.txt".into()],
    )
    .await
    .unwrap();
    let id = w.tip("refs/stash");
    assert!(reply.contains(&id));
    assert_eq!(
        git(&linked, &["show", &format!("{id}:a.txt")]),
        "selected here"
    );
    assert_eq!(read(&linked, "other.txt"), "base\n");
    assert_eq!(read(&linked, "a.txt"), "one\n");
    assert_eq!(read(&w.clone, "a.txt"), "not selected here\n");
}
