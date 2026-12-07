//! A channel's target branch against real repos: what its form shows,
//! and edits that set, share and clear it.

use super::*;
use crate::event_loop::channels::{create_channel, update_channel, ChannelEdit};
use crate::event_loop::subagents::tests::{fixture, Fixture};
use crate::local_git::tests::{git, world_on};
use aura_store_db::{ChannelPlacement, NewChannel};

#[tokio::test]
async fn a_master_only_channel_shows_origins_default_branch() {
    let world = world_on("master");
    let view = view_of(&world.clone, None).await.unwrap();
    assert_eq!(view.branch, "master");
    assert_eq!(view.source, TargetBranchSource::RemoteDefault);
    assert_eq!((view.setting, view.note), (None, None));
    let elsewhere = tempfile::tempdir().unwrap();
    assert_eq!(view_of(elsewhere.path(), None).await, None);
}

#[tokio::test]
async fn a_target_origin_lacks_says_so() {
    let world = world_on("master");
    git(&world.clone, &["config", "aura.target", "main"]);
    let view = view_of(&world.clone, Some("main")).await.unwrap();
    assert_eq!(view.branch, "main");
    assert_eq!(view.source, TargetBranchSource::Setting);
    let note = view.note.unwrap_or_default();
    assert!(note.contains("origin has no branch main"), "{note}");
    assert!(
        !note.contains("yet"),
        "origin has master, so the queue won't make main: {note}"
    );
}

/// A clone with no commit of an origin whose only branch is a member's:
/// the merge queue makes the target there itself.
#[tokio::test]
async fn a_target_an_origin_of_member_branches_lacks_is_made_by_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let origin = dir.path().join("origin.git");
    let origin_url = origin.to_str().unwrap();
    let (seed, clone) = (dir.path().join("seed"), dir.path().join("clone"));
    git(
        dir.path(),
        &["init", "-q", "--bare", "-b", "main", origin_url],
    );
    for repo in [&seed, &clone] {
        std::fs::create_dir_all(repo).unwrap();
        git(repo, &["init", "-q", "-b", "main"]);
        git(repo, &["remote", "add", "origin", origin_url]);
    }
    crate::local_git::tests::write(&seed, "a.txt", "member work\n");
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "member work"]);
    git(
        &seed,
        &["push", "-q", "origin", "HEAD:refs/heads/aura/x-0123abcd"],
    );
    git(&clone, &["fetch", "-q", "origin"]);

    let view = view_of(&clone, None).await.unwrap();
    assert_eq!(view.branch, "main");
    let note = view.note.unwrap_or_default();
    assert_eq!(
        note,
        "origin has no main yet: the merge queue creates it when it lands the first entry"
    );
}

#[test]
fn only_plain_branch_names_are_kept() {
    assert_eq!(checked(Some("  ".into())).unwrap(), None);
    assert_eq!(checked(None).unwrap(), None);
    assert_eq!(
        checked(Some(" master ".into())).unwrap().as_deref(),
        Some("master")
    );
    for bad in ["two words", "-x", "a..b", "a'b"] {
        assert!(checked(Some(bad.into())).is_err(), "{bad}");
    }
}

fn new_channel(slug: &str, project_id: &str, target: Option<&str>) -> NewChannel {
    NewChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        project_id: Some(project_id.to_string()),
        target_branch: target.map(str::to_string),
        ..NewChannel::default()
    }
}

fn retarget(project_id: &str, target: Option<&str>) -> ChannelEdit {
    ChannelEdit {
        slug: String::new(),
        title: String::new(),
        description: String::new(),
        project_id: Some(project_id.to_string()),
        working_folder: None,
        placement: ChannelPlacement::Local,
        target_branch: target.map(str::to_string),
    }
}

/// A `master` repo with `release` and `develop` on origin, a hub with
/// it as a project, and the project's id.
fn repo_with_branches() -> (crate::local_git::tests::World, Fixture, String) {
    let world = world_on("master");
    for branch in ["release", "develop"] {
        git(
            &world.seed,
            &["push", "-q", "origin", &format!("master:{branch}")],
        );
    }
    git(&world.clone, &["fetch", "-q", "origin"]);
    let fixture = fixture("unused");
    let (agent, _) = lock(&fixture.hub.registry)
        .open_project(&world.clone)
        .unwrap();
    let project = agent.project_id.unwrap();
    (world, fixture, project)
}

/// The repo's `aura.target`, if set.
fn setting(top: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["config", "--get", "aura.target"])
        .current_dir(top)
        .output()
        .unwrap();
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

#[tokio::test]
async fn a_channels_setting_is_applied_and_the_latest_of_two_wins() {
    let (world, fixture, project) = repo_with_branches();
    let hub = &fixture.hub;
    let grid = create_channel(hub, new_channel("grid", &project, Some(" release ")))
        .await
        .unwrap();
    assert_eq!(grid.target_branch.as_deref(), Some("release"));
    let said = edited(hub, &grid.id, true).await.unwrap().unwrap();
    assert_eq!(said, "#grid's merge queue lands on release");
    assert_eq!(setting(&world.clone).as_deref(), Some("release"));

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let docs = create_channel(hub, new_channel("docs", &project, Some("develop")))
        .await
        .unwrap();
    edited(hub, &docs.id, true).await.unwrap();
    assert_eq!(setting(&world.clone).as_deref(), Some("develop"));
    let mut summaries = crate::event_loop::channels::channel_summaries(hub)
        .await
        .unwrap();
    hub.coordinated.channel_targets.fill(&mut summaries);
    let grid_view = summaries
        .iter()
        .find(|channel| channel.id == grid.id)
        .and_then(|channel| channel.target.clone())
        .unwrap();
    assert_eq!(grid_view.branch, "develop");
    assert!(grid_view
        .note
        .unwrap_or_default()
        .contains("another channel"));
}

#[tokio::test]
async fn clearing_applies_the_other_channels_setting_then_detects_it() {
    let (world, fixture, project) = repo_with_branches();
    let hub = &fixture.hub;
    let grid = create_channel(hub, new_channel("grid", &project, Some("release")))
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let docs = create_channel(hub, new_channel("docs", &project, Some("develop")))
        .await
        .unwrap();
    edited(hub, &docs.id, true).await.unwrap();
    let updated = update_channel(hub, &docs.id, retarget(&project, None))
        .await
        .unwrap();
    assert!(updated.retargeted);
    edited(hub, &docs.id, true).await.unwrap();
    assert_eq!(setting(&world.clone).as_deref(), Some("release"));
    update_channel(hub, &grid.id, retarget(&project, Some("")))
        .await
        .unwrap();
    let said = edited(hub, &grid.id, true).await.unwrap().unwrap();
    assert_eq!(said, "#grid's merge queue lands on master");
    assert_eq!(setting(&world.clone), None);

    let refused = update_channel(hub, &grid.id, retarget(&project, Some("a b"))).await;
    assert!(refused.is_err());
    let same = update_channel(hub, &grid.id, retarget(&project, None))
        .await
        .unwrap();
    assert!(!same.retargeted, "nothing changed");
}
