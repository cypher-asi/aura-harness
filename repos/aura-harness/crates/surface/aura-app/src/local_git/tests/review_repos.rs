//! Checking out a member's branch for review, and going back to main.

use super::{git, read, world, write};
use crate::local_git::review::ReviewError;
use crate::local_git::{check_out, sync, Reviewed};

#[tokio::test]
async fn a_member_branch_is_checked_out_and_main_still_follows() {
    let world = world();
    let tip = world.push_branch("aura/x-rus1", "x.txt");
    let reviewed = check_out(&world.repo(), "aura/x-rus1").await.unwrap();
    assert_eq!(
        reviewed,
        Reviewed::CheckedOut {
            branch: "aura/x-rus1".to_string(),
            tip: tip.clone()
        }
    );
    assert_eq!(world.head_branch(), "aura/x-rus1");
    assert_eq!(read(&world.clone, "x.txt"), "member work\n");

    let landed = world.land("b.txt", "new\n");
    let synced = sync(&world.repo()).await.unwrap();
    assert_eq!(synced.state.reviewing.as_deref(), Some("aura/x-rus1"));
    assert_eq!(world.tip("main"), landed, "main moves while reviewing");

    let back = check_out(&world.repo(), "main").await.unwrap();
    assert_eq!(back, Reviewed::BackOnTarget);
    assert_eq!(world.head_branch(), "main");
    assert_eq!(read(&world.clone, "b.txt"), "new\n");
}

#[tokio::test]
async fn a_new_push_to_the_reviewed_branch_is_picked_up() {
    let world = world();
    world.push_branch("aura/x-rus1", "x.txt");
    check_out(&world.repo(), "aura/x-rus1").await.unwrap();
    git(&world.seed, &["switch", "-q", "aura/x-rus1"]);
    write(&world.seed, "x.txt", "fixed\n");
    git(&world.seed, &["commit", "-qam", "fix"]);
    git(&world.seed, &["push", "-q", "origin", "aura/x-rus1"]);
    check_out(&world.repo(), "aura/x-rus1").await.unwrap();
    assert_eq!(read(&world.clone, "x.txt"), "fixed\n");
}

#[tokio::test]
async fn a_dirty_checkout_is_not_switched() {
    let world = world();
    world.push_branch("aura/x-rus1", "x.txt");
    write(&world.clone, "a.txt", "my edit\n");
    let refused = check_out(&world.repo(), "aura/x-rus1").await.unwrap_err();
    assert!(
        matches!(&refused, ReviewError::Refused(why) if why.contains("a.txt")),
        "{refused}"
    );
    assert_eq!(world.head_branch(), "main");
    assert_eq!(read(&world.clone, "a.txt"), "my edit\n");
}

#[tokio::test]
async fn a_local_branch_with_its_own_commits_is_not_moved() {
    let world = world();
    world.push_branch("aura/x-rus1", "x.txt");
    git(&world.clone, &["fetch", "-q", "origin"]);
    git(
        &world.clone,
        &["switch", "-q", "-c", "aura/x-rus1", "origin/aura/x-rus1"],
    );
    let mine = world.commit_locally("mine.txt", "local\n");
    git(&world.clone, &["switch", "-q", "main"]);
    let refused = check_out(&world.repo(), "aura/x-rus1").await.unwrap_err();
    assert!(
        matches!(&refused, ReviewError::Refused(why) if why.contains("not on origin")),
        "{refused}"
    );
    assert_eq!(world.tip("aura/x-rus1"), mine);
    assert_eq!(world.head_branch(), "main");
}

#[tokio::test]
async fn a_branch_in_a_member_worktree_is_reported_there() {
    let world = world();
    world.push_branch("aura/x-rus1", "x.txt");
    git(&world.clone, &["fetch", "-q", "origin"]);
    let worktree = world.clone.with_file_name("member-worktree");
    git(
        &world.clone,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "aura/x-rus1",
            worktree.to_str().unwrap(),
            "origin/aura/x-rus1",
        ],
    );
    let reviewed = check_out(&world.repo(), "aura/x-rus1").await.unwrap();
    assert!(
        matches!(&reviewed, Reviewed::Elsewhere { path, .. } if path.ends_with("member-worktree")),
        "{reviewed:?}"
    );
    assert_eq!(world.head_branch(), "main");
}

#[tokio::test]
async fn an_unknown_or_unsafe_branch_is_refused() {
    let world = world();
    let refused = check_out(&world.repo(), "aura/none").await.unwrap_err();
    assert!(matches!(refused, ReviewError::Refused(_)), "{refused}");
    let refused = check_out(&world.repo(), "--force").await.unwrap_err();
    assert!(matches!(refused, ReviewError::Refused(_)), "{refused}");
    assert_eq!(world.head_branch(), "main");
}
