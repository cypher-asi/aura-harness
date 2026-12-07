//! A member a local channel starts works in, starts from, and ships from
//! the channel's own repository, whatever branch the shared checkout is
//! on and whatever an older member left unpushed there.

use super::super::prompt::CHECKOUTS_NOTE;
use super::super::*;
use super::support::{add_member, new_channel_in, spawn_under};
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::tests::support::open_project;
use aura_exec_merge_queue::RepoPaths;
use aura_exec_tools::git_tool::{
    git_ship_impl, start_task_branch, PushPolicy, PushTarget, ShipRequest,
};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(20);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn has_git() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// A project repo under `root` whose `main` is pushed to a bare origin,
/// checked out on an older member's branch with a commit origin doesn't
/// have, as the user's shared checkout is while that member works in it.
/// Returns the repo, the origin and the shipped commit.
fn shared_checkout_mid_task(root: &Path) -> (PathBuf, PathBuf, String) {
    let origin = root.join("origin.git");
    let repo = root.join("deck");
    std::fs::create_dir_all(&repo).unwrap();
    git(
        root,
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            origin.to_str().unwrap(),
        ],
    );
    git(&repo, &["init", "-q", "-b", "main"]);
    for (key, value) in [("user.name", "t"), ("user.email", "t@t")] {
        git(&repo, &["config", key, value]);
    }
    std::fs::write(repo.join("slides.md"), "# Deck\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "first"]);
    git(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(&repo, &["push", "-q", "origin", "main"]);
    let shipped = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["checkout", "-q", "-b", "aura/older-member-eng11"]);
    std::fs::write(repo.join("theirs.md"), "unpushed\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(
        &repo,
        &["commit", "-qm", "the older member's unpushed work"],
    );
    (repo, origin, shipped)
}

fn ship_request(message: &str) -> ShipRequest<'_> {
    ShipRequest {
        message,
        target: "main",
        push: PushTarget::default(),
        timeout: TIMEOUT,
        push_policy: PushPolicy::single(TIMEOUT),
        task: None,
        credit: None,
    }
}

#[tokio::test]
async fn a_new_member_works_in_starts_from_and_ships_from_the_channels_repo() {
    if !has_git() {
        return;
    }
    let fixture = fixture("unused");
    let root = tempfile::tempdir().unwrap();
    let (repo, origin, shipped) = shared_checkout_mid_task(root.path());
    let (project_id, project_folder) = open_project(&fixture.hub, &repo);
    let channel = create_channel(&fixture.hub, new_channel_in("deck", &project_id))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");

    // It works in a checkout of the channel's repository: the one the
    // merge queue takes its pushes into.
    let folder = lock(&fixture.hub.registry).project_folder(member).unwrap();
    assert_ne!(
        folder, project_folder,
        "its own checkout, not the shared one"
    );
    let common = |dir: PathBuf| async move { RepoPaths::of(&dir).await.unwrap().common };
    assert_eq!(
        common(folder.clone()).await,
        common(project_folder.clone()).await
    );
    // It starts from what is shipped, not the older member's branch.
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), shipped);
    assert!(!folder.join("theirs.md").exists());

    // Its prompt says where it works; the coordinator's, how to brief.
    let prompt = channel_prompt(&fixture.hub, member).unwrap();
    assert!(
        prompt.contains(&format!("Your checkout: {}.", folder.display())),
        "{prompt}"
    );
    let briefing = channel_prompt(&fixture.hub, channel.coordinator).unwrap();
    assert!(briefing.contains(CHECKOUTS_NOTE), "{briefing}");

    // It starts a task branch and ships its work, and only its work.
    let started = start_task_branch(&folder, "aura/deck-fix-rev1", "main", TIMEOUT)
        .await
        .unwrap();
    assert_eq!(started.base, shipped);
    std::fs::write(folder.join("mine.md"), "the new member's work\n").unwrap();
    let done = git_ship_impl(&folder, ship_request("fix the deck"))
        .await
        .unwrap();
    assert_eq!(done.branch, "aura/deck-fix-rev1");
    let files = git(&origin, &["ls-tree", "-r", "--name-only", &done.branch]);
    assert!(
        files.contains("mine.md") && !files.contains("theirs.md"),
        "{files}"
    );
    // The shared checkout is as the older member left it.
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "aura/older-member-eng11"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
}

/// A member's folder that lost its `.git` (archived, then the folder made
/// again empty) is made a worktree again on the member's branch before a
/// session works in it: git there never reaches the user's checkout.
#[tokio::test]
async fn a_members_session_makes_its_lost_worktree_again() {
    if !has_git() {
        return;
    }
    let fixture = fixture("unused");
    let root = tempfile::tempdir().unwrap();
    let (repo, _origin, _shipped) = shared_checkout_mid_task(root.path());
    let (project_id, _) = open_project(&fixture.hub, &repo);
    let channel = create_channel(&fixture.hub, new_channel_in("deck", &project_id))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let folder = lock(&fixture.hub.registry).project_folder(member).unwrap();
    let branch = git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]);

    let removed = crate::isolation::member::remove_member_worktree(&folder).unwrap();
    assert_eq!(removed, crate::isolation::member::Removal::Removed);
    std::fs::create_dir_all(&folder).unwrap();
    assert!(!folder.join(".git").exists());

    let opened = crate::event_loop::agents::session_folder(&fixture.hub, member).unwrap();
    assert_eq!(opened.as_deref(), Some(folder.as_path()));
    assert_eq!(git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    assert_eq!(
        Path::new(&git(&folder, &["rev-parse", "--show-toplevel"])),
        folder.canonicalize().unwrap()
    );
}

/// A member a coordinator spawns with `task` runs its very first session
/// in the worktree joining the channel gave it, not in the coordinator's
/// folder, the user's checkout.
#[tokio::test]
async fn a_spawned_members_first_session_runs_in_its_own_worktree() {
    if !has_git() {
        return;
    }
    let mut fixture = fixture("Done.");
    let root = tempfile::tempdir().unwrap();
    let (repo, _origin, _shipped) = shared_checkout_mid_task(root.path());
    let (project_id, project_folder) = open_project(&fixture.hub, &repo);
    let channel = create_channel(&fixture.hub, new_channel_in("deck", &project_id))
        .await
        .unwrap();

    let child = spawn_under(&mut fixture, channel.coordinator).await;
    let own = lock(&fixture.hub.registry).project_folder(child).unwrap();
    assert!(own.join(".git").exists(), "{}", own.display());
    let finished = fixture.hub.take_finished();
    let ran = finished
        .iter()
        .find(|session| session.agent_id() == child)
        .unwrap();
    let workspace = ran.kernel.agent_workspace();
    assert_eq!(workspace, own);
    assert_ne!(workspace, project_folder);
}

/// A member an older build gave a relative folder, whose worktree git
/// made in another folder (from the repository's top): once the folder
/// is anchored as the app opens, its session moves the worktree back to
/// it, work and all, instead of failing on the worktree git still has.
#[tokio::test]
async fn a_mispathed_members_session_moves_its_worktree_back() {
    if !has_git() {
        return;
    }
    let fixture = fixture("unused");
    let root = tempfile::tempdir().unwrap();
    let (repo, _origin, _shipped) = shared_checkout_mid_task(root.path());
    let (project_id, _) = open_project(&fixture.hub, &repo);
    let channel = create_channel(&fixture.hub, new_channel_in("deck", &project_id))
        .await
        .unwrap();
    let member = add_member(&fixture, channel.coordinator, "reviewer");
    let folder = lock(&fixture.hub.registry).project_folder(member).unwrap();
    let branch = git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]);
    std::fs::write(folder.join("wip.md"), "unsaved\n").unwrap();

    // Where the older build's git made it, and what the app stored.
    let misplaced = repo
        .join("aura_data/worktrees")
        .join(folder.file_name().unwrap());
    std::fs::create_dir_all(misplaced.parent().unwrap()).unwrap();
    git(
        &repo,
        &[
            "worktree",
            "move",
            folder.to_str().unwrap(),
            misplaced.to_str().unwrap(),
        ],
    );
    std::fs::create_dir_all(&folder).unwrap();
    let launch = lock(&fixture.hub.registry)
        .data_dir()
        .parent()
        .unwrap()
        .to_path_buf();
    let relative = Path::new(".").join(folder.strip_prefix(&launch).unwrap());
    {
        let mut registry = lock(&fixture.hub.registry);
        registry.set_folder(member, relative).unwrap();
        crate::session::opening::anchor_relative_folders(&mut registry, &launch);
    }

    let opened = crate::event_loop::agents::session_folder(&fixture.hub, member).unwrap();
    assert_eq!(opened.as_deref(), Some(folder.as_path()));
    assert!(!misplaced.exists());
    assert_eq!(git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    assert_eq!(
        Path::new(&git(&folder, &["rev-parse", "--show-toplevel"])),
        folder.canonicalize().unwrap()
    );
    assert_eq!(git(&folder, &["status", "--porcelain"]), "?? wip.md");
}

#[tokio::test]
async fn local_fallback_gives_cloud_members_isolated_persistent_worktrees() {
    if !has_git() {
        return;
    }
    let fixture = fixture("unused");
    let root = tempfile::tempdir().unwrap();
    let (repo, _, shipped) = shared_checkout_mid_task(root.path());
    let (project_id, project_folder) = open_project(&fixture.hub, &repo);
    let channel = create_channel(&fixture.hub, new_channel_in("fallback", &project_id))
        .await
        .unwrap();
    let member = add_agent_placed(
        &fixture.hub,
        channel.coordinator,
        "reviewer",
        Some(ChannelPlacement::Cloud),
    )
    .unwrap()
    .agent_id();
    assert!(lock(&fixture.hub.cloud_members).contains(&member));
    super::super::local::prepare(&fixture.hub, member).unwrap();
    super::super::local::default_here(&fixture.hub, member).unwrap();
    let folder = lock(&fixture.hub.registry).project_folder(member).unwrap();
    assert_ne!(folder, project_folder);
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), shipped);
    assert!(!folder.join("theirs.md").exists());
    assert!(!lock(&fixture.hub.cloud_members).contains(&member));
    let store = fixture.hub.channels.as_ref().unwrap();
    let row = store
        .members(&channel.id)
        .unwrap()
        .into_iter()
        .find(|m| m.agent_id == member)
        .unwrap();
    assert_eq!(row.placement, Some(ChannelPlacement::Local));
    assert_eq!(
        super::support::stored_placement(&fixture, member).1,
        Some(folder)
    );
}
