//! Restoring checkpoints: a session move (acceptance 1), the newest of
//! several, never over uncommitted work, a reset branch's own commits kept.

use super::*;

/// A member on `aura/task-ab12` with 3 commits nobody pushed, 2 modified
/// tracked files and an untracked one, checkpointed at `now_ms`.
async fn member_with_work(fixture: &Fixture, now_ms: u64) -> (PathBuf, Saved) {
    let repo = fixture.clone_as("old-machine");
    git(&repo, &["checkout", "-q", "-b", "aura/task-ab12"]);
    for n in 0..3 {
        write(&repo, &format!("src/step{n}.rs"), &format!("// step {n}\n"));
        commit_all(&repo, &format!("step {n}"));
    }
    write(&repo, "README.md", "half-written docs\n");
    write(&repo, "lib.rs", "fn main() { todo(); }\n");
    write(&repo, "scratch/plan.md", "next: finish\n");
    let saved = checkpoint(&repo, &request(now_ms)).await.expect("saved");
    (repo, saved)
}

#[tokio::test]
async fn a_moved_session_gets_its_branch_tip_files_and_untracked_files_back() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let (old, saved) = member_with_work(&fixture, 1_000).await;
    // The new machine: the member's branch started afresh at main.
    let new = fixture.clone_as("new-machine");
    git(&new, &["checkout", "-q", "-b", "aura/task-ab12"]);

    let restored = restore(&new, MEMBER).await;

    assert_eq!(restored.state, RestoreState::Restored, "{restored:?}");
    assert_eq!(restored.sha.as_deref(), Some(saved.sha.as_str()));
    assert_eq!(restored.at_ms, Some(1_000));
    assert_eq!(
        git(&new, &["rev-parse", "HEAD"]),
        git(&old, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        git(&new, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "aura/task-ab12"
    );
    assert_eq!(
        git(&new, &["status", "--porcelain"]),
        git(&old, &["status", "--porcelain"])
    );
    for file in ["README.md", "lib.rs", "scratch/plan.md"] {
        assert_eq!(read(&new, file), read(&old, file), "{file}");
    }
    assert_eq!(restored.ahead.len(), 3, "{restored:?}");
    assert_eq!(restored.files.len(), 3, "{restored:?}");
    assert_eq!(restored.displaced, None, "main is on the remote");

    let again = restore(&new, MEMBER).await;
    assert_eq!(again.state, RestoreState::AlreadyThere, "{again:?}");
}

#[tokio::test]
async fn a_workspace_with_changes_of_its_own_is_never_overwritten() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    member_with_work(&fixture, 1_000).await;
    let new = fixture.clone_as("new-machine");
    write(&new, "mine.txt", "newer work\n");
    let head = git(&new, &["rev-parse", "HEAD"]);

    let refused = restore(&new, MEMBER).await;

    assert_eq!(refused.state, RestoreState::RefusedDirty, "{refused:?}");
    assert_eq!(read(&new, "mine.txt"), "newer work\n");
    assert_eq!(git(&new, &["rev-parse", "HEAD"]), head);
}

#[tokio::test]
async fn newer_commits_in_the_workspace_win() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let (old, _) = member_with_work(&fixture, 1_000).await;
    commit_all(&old, "committed what was saved");
    let head = git(&old, &["rev-parse", "HEAD"]);

    let kept = restore(&old, MEMBER).await;

    assert_eq!(kept.state, RestoreState::WorkspaceNewer, "{kept:?}");
    assert_eq!(git(&old, &["rev-parse", "HEAD"]), head);
}

#[tokio::test]
async fn the_newest_checkpoint_wins_and_a_reset_branchs_own_commits_are_kept() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let (old, _) = member_with_work(&fixture, 1_000).await;
    git(&old, &["stash", "-u", "-q"]);
    git(&old, &["checkout", "-q", "-b", "aura/next-ab12"]);
    write(&old, "next.txt", "the next task\n");
    let newest = checkpoint(&old, &request(5_000)).await.expect("saved");
    // A machine whose branch holds a commit of its own nobody saved.
    let other = fixture.clone_as("other");
    git(&other, &["checkout", "-q", "-b", "aura/next-ab12"]);
    write(&other, "stray.txt", "x\n");
    commit_all(&other, "stray");
    let stray = git(&other, &["rev-parse", "HEAD"]);

    let restored = restore(&other, MEMBER).await;

    assert_eq!(restored.state, RestoreState::Restored, "{restored:?}");
    assert_eq!(restored.sha.as_deref(), Some(newest.sha.as_str()));
    assert_eq!(read(&other, "next.txt"), "the next task\n");
    let displaced = format!("{DISPLACED_PREFIX}aura/next-ab12");
    assert_eq!(restored.displaced.as_deref(), Some(displaced.as_str()));
    assert_eq!(git(&other, &["rev-parse", &displaced]), stray);
}

#[tokio::test]
async fn a_member_without_checkpoints_has_nothing_to_restore() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    let none = restore(&repo, MEMBER).await;
    assert_eq!(none.state, RestoreState::NoCheckpoint, "{none:?}");
}
