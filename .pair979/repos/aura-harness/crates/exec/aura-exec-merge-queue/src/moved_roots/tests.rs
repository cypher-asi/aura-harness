use super::*;
use std::process::Command;

#[test]
fn a_folder_moved_whole_under_a_prefix_is_found() {
    let listing = "R100\tcrates/q/src/lib.rs\trepos/h/crates/q/src/lib.rs\n\
                   R100\tcrates/q/src/runner/link.rs\trepos/h/crates/q/src/runner/link.rs\n\
                   R100\tgateway/a.rs\trepos/aura-gateway/a.rs\n\
                   R090\tdocs/x.md\tdocs/y.md\n\
                   R100\tsrc/a.rs\trepos/h/src/a.rs\n\
                   D\tsrc/b.rs\n\
                   R100\tCargo.toml\trepos/h/Cargo.toml";
    let moved = moved_roots(listing);
    assert_eq!(moved.get("crates").map(String::as_str), Some("repos/h/"));
    assert_eq!(
        moved.get("gateway"),
        None,
        "renamed, not moved under a prefix"
    );
    assert_eq!(moved.get("docs"), None, "a rename inside it");
    assert_eq!(moved.get("src"), None, "a file was deleted, not moved");
    assert_eq!(moved.len(), 1, "a file at the top is no folder: {moved:?}");
    assert_eq!(
        new_place("crates/q/src/runner/link/pause.rs", &moved).as_deref(),
        Some("repos/h/crates/q/src/runner/link/pause.rs")
    );
    assert_eq!(new_place("README.md", &moved), None);
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .status()
        .unwrap();
    assert!(ok.success(), "git {args:?}");
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Main moved `crates/` under `repos/h/`; a branch from before it added a
/// file in a folder that is new on the branch, `runner/link/pause.rs`, and
/// edited the file next to that folder, `runner/link.rs`, to declare it:
/// what #278 did across the `repos/` move. Returns the repo, merged with
/// `--no-ff` as the queue merges an entry.
fn merged_across_a_root_move() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    git(top, &["init", "-q", "-b", "main"]);
    write(top, "crates/q/src/runner/link.rs", "a\n");
    write(top, "crates/q/src/lib.rs", "b\n");
    write(top, "README.md", "r\n");
    git(top, &["add", "-A"]);
    git(top, &["commit", "-qm", "base"]);
    git(top, &["checkout", "-qb", "entry"]);
    write(top, "crates/q/src/runner/link/pause.rs", "p\n");
    write(top, "crates/q/src/runner/link.rs", "a\nmod pause;\n");
    git(top, &["add", "-A"]);
    git(top, &["commit", "-qm", "entry"]);
    git(top, &["checkout", "-q", "main"]);
    std::fs::create_dir_all(top.join("repos/h")).unwrap();
    git(top, &["mv", "crates", "repos/h/crates"]);
    git(top, &["commit", "-qm", "move"]);
    git(
        top,
        &[
            "-c",
            "merge.directoryRenames=true",
            "merge",
            "-q",
            "--no-ff",
            "--no-edit",
            "entry",
        ],
    );
    dir
}

#[tokio::test]
async fn files_added_under_a_folder_moved_from_the_top_follow_it() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = merged_across_a_root_move();
    let top = dir.path();
    // Git leaves them at the old place, as it did for `pause.rs` (#277).
    assert!(top.join("crates/q/src/runner/link/pause.rs").is_file());

    let base = git::ok(
        top,
        &["merge-base", "HEAD^1", "HEAD^2"],
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    let moves = follow_moved_roots(top, (&base, "HEAD^1"), Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(
        moves,
        [(
            "crates/q/src/runner/link/pause.rs".to_string(),
            "repos/h/crates/q/src/runner/link/pause.rs".to_string()
        )]
    );
    let link = std::fs::read_to_string(top.join("repos/h/crates/q/src/runner/link.rs")).unwrap();
    assert!(
        link.contains("mod pause;"),
        "the edit followed the move: {link}"
    );
    assert!(top
        .join("repos/h/crates/q/src/runner/link/pause.rs")
        .is_file());
    assert!(
        !top.join("crates").exists(),
        "nothing left at the old place"
    );
    assert!(top.join("README.md").is_file(), "a file at the top stays");
}

#[tokio::test]
async fn a_merge_with_no_folder_moved_moves_nothing() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = merged_across_a_root_move();
    let top = dir.path();
    // From the entry's side nothing moved: it keeps its paths.
    let base = git::ok(
        top,
        &["merge-base", "HEAD^1", "HEAD^2"],
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    let moves = follow_moved_roots(top, (&base, "HEAD^2"), Duration::from_secs(10))
        .await
        .unwrap();
    assert!(moves.is_empty(), "{moves:?}");
}

#[tokio::test]
async fn a_folder_that_kept_files_is_no_move() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    git(top, &["init", "-q", "-b", "main"]);
    write(top, "scripts/a.sh", "a\n");
    write(top, "scripts/b.sh", "b\n");
    git(top, &["add", "-A"]);
    git(top, &["commit", "-qm", "base"]);
    git(top, &["checkout", "-qb", "entry"]);
    write(top, "scripts/c.sh", "c\n");
    git(top, &["add", "-A"]);
    git(top, &["commit", "-qm", "entry"]);
    git(top, &["checkout", "-q", "main"]);
    // One script moves away; the folder stays, with `b.sh`.
    std::fs::create_dir_all(top.join("old/scripts")).unwrap();
    git(top, &["mv", "scripts/a.sh", "old/scripts/a.sh"]);
    git(top, &["commit", "-qm", "move one"]);
    git(top, &["merge", "-q", "--no-ff", "--no-edit", "entry"]);
    let mut how = String::new();
    let moved = after_merge(top, Duration::from_secs(10), &mut how)
        .await
        .unwrap();
    assert_eq!(moved, 0);
    assert!(
        top.join("scripts/c.sh").is_file(),
        "left where the branch put it"
    );
    assert!(how.is_empty());
}

#[tokio::test]
async fn after_a_merge_the_moves_are_in_the_merge_commit() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = merged_across_a_root_move();
    let top = dir.path();
    let before = git::ok(
        top,
        &["rev-parse", "HEAD^1", "HEAD^2"],
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    let mut how = String::from("merged");
    let moved = after_merge(top, Duration::from_secs(10), &mut how)
        .await
        .unwrap();
    assert_eq!(moved, 1);
    assert!(how.contains("moved 1 file(s)"), "{how}");
    let parents = git::ok(
        top,
        &["rev-parse", "HEAD^1", "HEAD^2"],
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    assert_eq!(parents, before, "the same merge, amended");
    let status = git::ok(top, &["status", "--porcelain"], Duration::from_secs(10))
        .await
        .unwrap();
    assert!(status.is_empty(), "nothing left to commit: {status}");
    let tree = git::ok(top, &["ls-files"], Duration::from_secs(10))
        .await
        .unwrap();
    assert!(
        tree.contains("repos/h/crates/q/src/runner/link/pause.rs"),
        "{tree}"
    );
}
