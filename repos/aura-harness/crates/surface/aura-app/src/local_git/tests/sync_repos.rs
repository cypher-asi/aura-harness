//! Syncing the user's clone after landings: in sync, behind, and every
//! case where moving would clash or lose work.

use super::{git, read, world, write};
use crate::local_git::git::{run, GitError};
use crate::local_git::{sync, SyncKind};

#[tokio::test]
async fn in_sync_changes_nothing() {
    let world = world();
    let before = world.tip("main");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::InSync, "{:?}", synced.state);
    assert_eq!(synced.moved, None);
    assert_eq!(world.tip("main"), before);
}

#[tokio::test]
async fn behind_with_main_checked_out_fast_forwards_it() {
    let world = world();
    let landed = world.land("a.txt", "two\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::InSync, "{:?}", synced.state);
    let moved = synced.moved.unwrap();
    assert_eq!((moved.to.as_str(), moved.commits), (landed.as_str(), 1));
    assert_eq!(world.tip("main"), landed);
    assert_eq!(read(&world.clone, "a.txt"), "two\n");
}

#[tokio::test]
async fn behind_with_main_checked_out_nowhere_moves_the_branch() {
    let world = world();
    git(&world.clone, &["switch", "-q", "-c", "feature"]);
    let landed = world.land("b.txt", "new\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::InSync, "{:?}", synced.state);
    assert_eq!(synced.state.reviewing.as_deref(), Some("feature"));
    assert!(synced.moved.is_some());
    assert_eq!(world.tip("main"), landed);
    assert_eq!(
        world.head_branch(),
        "feature",
        "the checkout stays where it is"
    );
    assert!(!world.clone.join("b.txt").exists());
}

#[tokio::test]
async fn dirty_files_the_update_changes_block_it_and_are_kept() {
    let world = world();
    let before = world.tip("main");
    world.land("a.txt", "two\n");
    write(&world.clone, "a.txt", "my edit\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::Blocked);
    let reason = synced.state.reason.unwrap();
    assert!(reason.contains("a.txt"), "{reason}");
    assert_eq!(synced.moved, None);
    assert_eq!(world.tip("main"), before);
    assert_eq!(read(&world.clone, "a.txt"), "my edit\n");
}

#[tokio::test]
async fn an_untracked_file_the_update_adds_blocks_it_and_is_kept() {
    let world = world();
    let before = world.tip("main");
    world.land("new.txt", "theirs\n");
    write(&world.clone, "new.txt", "mine\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::Blocked, "{:?}", synced.state);
    assert_eq!(world.tip("main"), before);
    assert_eq!(read(&world.clone, "new.txt"), "mine\n");
}

#[tokio::test]
async fn dirty_files_elsewhere_carry_over() {
    let world = world();
    let landed = world.land("b.txt", "new\n");
    write(&world.clone, "a.txt", "my edit\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::InSync, "{:?}", synced.state);
    assert_eq!(world.tip("main"), landed);
    assert_eq!(read(&world.clone, "a.txt"), "my edit\n");
    assert_eq!(read(&world.clone, "b.txt"), "new\n");
}

#[tokio::test]
async fn a_merge_under_way_blocks_it() {
    let world = world();
    let before = world.tip("main");
    world.land("b.txt", "new\n");
    write(
        &world.clone.join(".git"),
        "MERGE_HEAD",
        &format!("{before}\n"),
    );
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::Blocked);
    assert!(synced.state.reason.unwrap().contains("a merge"));
    assert_eq!(world.tip("main"), before);
}

#[tokio::test]
async fn local_commits_not_on_origin_are_left_alone() {
    let world = world();
    let mine = world.commit_locally("mine.txt", "local\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::Blocked);
    assert_eq!(synced.state.ahead, 1);
    assert_eq!(world.tip("main"), mine);

    world.land("b.txt", "new\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.kind, SyncKind::Blocked);
    assert!(
        synced.state.reason.unwrap().contains("both moved"),
        "diverged"
    );
    assert_eq!(world.tip("main"), mine);
    assert_eq!(read(&world.clone, "mine.txt"), "local\n");
}

#[tokio::test]
async fn the_runner_refuses_forcing_before_git_runs() {
    let world = world();
    let refused = run(&world.clone, &["reset", "--hard", "origin/main"]).await;
    assert!(matches!(refused, Err(GitError::Refused { .. })));
    let refused = run(&world.clone, &["switch", "--discard-changes", "main"]).await;
    assert!(matches!(refused, Err(GitError::Refused { .. })));
}
