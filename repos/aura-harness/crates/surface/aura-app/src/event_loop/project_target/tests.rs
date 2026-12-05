//! A project's target branch against real repos: what Project info
//! shows, and an edit that sets and clears it.

use super::*;
use crate::event_loop::subagents::tests::fixture;
use crate::local_git::tests::{git, world_on};

#[tokio::test]
async fn a_master_only_project_shows_origins_default_branch() {
    let world = world_on("master");
    let view = view_of(&world.clone).await.unwrap();
    assert_eq!(view.branch, "master");
    assert_eq!(view.source, ProjectTargetSource::RemoteDefault);
    assert_eq!(view.setting, None);
    assert_eq!(view.note, None);
    let elsewhere = tempfile::tempdir().unwrap();
    assert_eq!(view_of(elsewhere.path()).await, None);
}

#[tokio::test]
async fn a_target_origin_lacks_says_so() {
    let world = world_on("master");
    git(&world.clone, &["config", "aura.target", "main"]);
    let view = view_of(&world.clone).await.unwrap();
    assert_eq!(view.branch, "main");
    assert_eq!(view.source, ProjectTargetSource::Setting);
    let note = view.note.unwrap_or_default();
    assert!(note.contains("origin has no branch main"), "{note}");
}

#[tokio::test]
async fn an_edit_sets_the_target_and_clearing_it_detects_it_again() {
    let world = world_on("master");
    git(&world.seed, &["push", "-q", "origin", "master:release"]);
    git(&world.clone, &["fetch", "-q", "origin"]);
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let (agent, _) = lock(&hub.registry).open_project(&world.clone).unwrap();
    let project_id = agent.project_id.unwrap();
    let project = lock(&hub.registry).project(&project_id).unwrap().clone();
    let edit = |branch: Option<&str>| ProjectTargetEdit {
        project_id: project.id.clone(),
        branch: branch.map(str::to_string),
    };

    let said = set(hub, &edit(Some(" release "))).await.unwrap();
    assert!(said.ends_with("lands on release"), "{said}");
    assert_eq!(git(&world.clone, &["config", "aura.target"]), "release");
    let mut summary = vec![ProjectSummary {
        folder: project.folder.display().to_string(),
        ..ProjectSummary::default()
    }];
    hub.coordinated.project_targets.fill(&mut summary);
    let view = summary[0].target.clone().unwrap();
    assert_eq!(view.branch, "release");
    assert_eq!(view.setting.as_deref(), Some("release"));

    let said = set(hub, &edit(None)).await.unwrap();
    assert!(said.contains("detected again: master"), "{said}");
    hub.coordinated.project_targets.fill(&mut summary);
    let view = summary[0].target.clone().unwrap();
    assert_eq!(view.source, ProjectTargetSource::RemoteDefault);

    let refused = set(hub, &edit(Some("not a branch"))).await.unwrap_err();
    assert!(refused.contains("not a valid branch name"), "{refused}");
    let missing = ProjectTargetEdit {
        project_id: "nope".to_string(),
        branch: None,
    };
    assert!(set(hub, &missing).await.is_err());
}
