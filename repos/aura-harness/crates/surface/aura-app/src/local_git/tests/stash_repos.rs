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
    write(dir, "other.txt", "unrelated index\n");
    git(dir, &["add", "--", "other.txt"]);
    write(dir, "other.txt", "unrelated edit\n");
    let message = stash(&w.repo(), &["a.txt".into()]).await.unwrap();
    let hash = w.tip("refs/stash");
    assert_ne!(hash, old);
    // Neither snapshot may smuggle an unrelated staged or unstaged change.
    let index = format!("{hash}^2");
    for tree in [&hash, &index] {
        assert_eq!(git(dir, &["diff", "--name-only", &head, tree]), "a.txt");
    }
    assert_eq!(git(dir, &["show", ":a.txt"]), "one");
    assert_eq!(read(dir, "a.txt"), "one\n");
    let preserved = || {
        assert_eq!(w.tip("HEAD"), head);
        assert_eq!(
            git(dir, &["stash", "list", "--format=%H"]),
            format!("{hash}\n{old}")
        );
        assert_eq!(git(dir, &["show", ":other.txt"]), "unrelated index");
        assert_eq!(read(dir, "other.txt"), "unrelated edit\n");
        assert_eq!(
            git(dir, &["ls-files", "--others", "--exclude-standard"]),
            "loose.txt"
        );
        assert_eq!(read(dir, "loose.txt"), "untracked work\n");
    };
    preserved();
    run_recovery(dir, &message, &index, &hash);
    assert_eq!(git(dir, &["show", ":a.txt"]), "indexed");
    assert_eq!(read(dir, "a.txt"), "working copy\n");
    preserved();
}

fn run_recovery(dir: &std::path::Path, message: &str, index: &str, hash: &str) {
    // Run the two advertised commands, not a reconstruction that might work
    // even if the instructions point at the wrong object or omit the path.
    let commands: Vec<_> = message
        .split('`')
        .skip(1)
        .step_by(2)
        .filter_map(|s| s.strip_prefix("git restore "))
        .collect();
    assert_eq!(commands.len(), 2, "{message}");
    for command in commands {
        let mut args = vec!["restore"];
        args.extend(command.split_whitespace().map(|s| s.trim_matches('\'')));
        assert!(args.ends_with(&["--", "a.txt"]), "{command}");
        let source = if args.contains(&"--staged") {
            index
        } else {
            hash
        };
        assert!(
            args.contains(&source) || args.contains(&format!("--source={source}").as_str()),
            "{command}"
        );
        git(dir, &args);
    }
}

#[tokio::test]
async fn stash_storage_failure_leaves_checkout_and_existing_stash_intact() {
    let w = fixture();
    edit_selected(&w);
    write(&w.clone, ".git/refs/stash.lock", "other writer\n");
    refused(&w, &["a.txt"]).await;
    assert_eq!(read(&w.clone, ".git/refs/stash.lock"), "other writer\n");
}

#[cfg(unix)]
#[tokio::test]
async fn cleanup_refusal_reports_durable_stash_and_keeps_intervening_edit() {
    use std::os::unix::fs::PermissionsExt;
    let w = fixture();
    let dir = &w.clone;
    edit_selected(&w);
    // Simulate an editor changing the file immediately after refs/stash moves.
    let hook = ".git/hooks/reference-transaction";
    write(
        dir,
        hook,
        "#!/bin/sh\nif test \"$1\" = committed; then echo later >a.txt; fi\n",
    );
    std::fs::set_permissions(dir.join(hook), std::fs::Permissions::from_mode(0o755)).unwrap();
    let error = stash(&w.repo(), &["a.txt".into()]).await.unwrap_err();
    let hash = w.tip("refs/stash");
    assert!(error.contains("checkout changed"), "{error}");
    assert_eq!(read(dir, "a.txt"), "later\n");
    assert_eq!(git(dir, &["show", ":a.txt"]), "indexed");
    run_recovery(dir, &error, &format!("{hash}^2"), &hash);
    assert_eq!(read(dir, "a.txt"), "working copy\n");
    assert_eq!(w.tip("refs/stash"), hash);
}

#[tokio::test]
async fn failed_worktree_conversion_leaves_both_versions_intact() {
    let w = fixture();
    edit_selected(&w);
    let dir = &w.clone;
    let before = state(&w);
    // Fail Git's conversion of the working copy into a stash blob.
    git(dir, &["config", "filter.reject.clean", "exit 1"]);
    git(dir, &["config", "filter.reject.required", "true"]);
    write(dir, ".git/info/attributes", "a.txt filter=reject\n");
    let result = stash(&w.repo(), &["a.txt".into()]).await;
    std::fs::remove_file(dir.join(".git/info/attributes")).unwrap();
    assert!(result.is_err(), "{result:?}");
    assert_eq!(state(&w), before);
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
