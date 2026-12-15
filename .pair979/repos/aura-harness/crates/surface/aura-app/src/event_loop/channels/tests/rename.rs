//! Renaming a channel: what follows the new slug, what keeps the old
//! one, and the slugs refused.

use super::super::*;
use super::support::{edit, new_channel, placement, spawn_under, store, summary_of};
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::tests::support::open_project;

/// What the edit form sends to rename a local channel to `slug`, keeping
/// its project as `project_id`.
fn renamed(slug: &str, project_id: Option<String>) -> ChannelEdit {
    ChannelEdit {
        slug: slug.to_string(),
        ..edit("", "Ship it.", project_id)
    }
}

/// The [`SlugRefused`] `error` is, else a panic naming it.
fn refusal(error: &anyhow::Error) -> &SlugRefused {
    error
        .downcast_ref::<SlugRefused>()
        .unwrap_or_else(|| panic!("a slug refusal: {error:#}"))
}

#[tokio::test]
async fn a_rename_shows_everywhere_and_the_old_slug_still_leads_to_the_channel() {
    let mut fixture = fixture("Looks good.");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let member = spawn_under(&mut fixture, channel.coordinator).await;

    update_channel(&fixture.hub, &channel.id, renamed(" web ", None))
        .await
        .unwrap();

    let summaries = channel_summaries(&fixture.hub).await.unwrap();
    let summary = summary_of(&summaries, &channel.id).unwrap();
    assert_eq!(summary.slug, "web");
    let prompt = channel_prompt(&fixture.hub, channel.coordinator).unwrap();
    assert!(prompt.contains("#web: Website relaunch"), "{prompt}");
    let store = store(&fixture);
    for slug in ["web", "site"] {
        let found = store.by_slug(slug).unwrap().unwrap();
        assert_eq!(
            (found.id.as_str(), found.slug.as_str()),
            (channel.id.as_str(), "web")
        );
    }
    for agent in [channel.coordinator, member] {
        assert_eq!(store.channel_of(&agent).unwrap(), Some(channel.id.clone()));
    }
    assert_eq!(store.members(&channel.id).unwrap().len(), 2);
}

#[tokio::test]
async fn a_slug_another_channel_has_or_had_is_refused_and_nothing_changes() {
    let fixture = fixture("unused");
    let site = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let docs = create_channel(&fixture.hub, new_channel("docs"))
        .await
        .unwrap();
    update_channel(&fixture.hub, &docs.id, renamed("manual", None))
        .await
        .unwrap();
    let before = store(&fixture).get(&site.id).unwrap();

    for (slug, reason) in [
        ("manual", "#manual is another channel's slug"),
        (
            "docs",
            "#docs was #manual's slug before it was renamed, and still leads there",
        ),
    ] {
        let edit = ChannelEdit {
            title: "Should not land".to_string(),
            ..renamed(slug, None)
        };
        let error = update_channel(&fixture.hub, &site.id, edit)
            .await
            .unwrap_err();
        assert_eq!(refusal(&error).reason, reason);
        assert_eq!(store(&fixture).get(&site.id).unwrap(), before, "{slug}");
    }
    let error = create_channel(&fixture.hub, new_channel("docs"))
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("was #manual's slug"),
        "{error:#}"
    );
}

#[tokio::test]
async fn an_invalid_slug_is_refused_and_nothing_changes() {
    let fixture = fixture("unused");
    let site = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let before = store(&fixture).get(&site.id).unwrap();
    for bad in ["Not Valid", "under_score", &"a".repeat(41)] {
        let error = update_channel(&fixture.hub, &site.id, renamed(bad, None))
            .await
            .unwrap_err();
        assert!(
            refusal(&error).reason.contains("not a valid slug"),
            "{error:#}"
        );
        assert_eq!(store(&fixture).get(&site.id).unwrap(), before, "{bad:?}");
    }
}

#[tokio::test]
async fn a_renamed_channel_without_a_project_keeps_its_first_folder() {
    let fixture = fixture("unused");
    let dir = tempfile::TempDir::new().unwrap();
    let (project_id, _) = open_project(&fixture.hub, dir.path());
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let (_, folder) = placement(&fixture, channel.coordinator);
    let folder = folder.unwrap();
    assert!(folder.ends_with("channels/site"), "{}", folder.display());

    // Renamed while it moves into a project: one batch.
    update_channel(&fixture.hub, &channel.id, renamed("web", Some(project_id)))
        .await
        .unwrap();
    let record = store(&fixture).get(&channel.id).unwrap().unwrap();
    assert_eq!(record.slug, "web");
    assert!(record.project_id.is_some());

    update_channel(&fixture.hub, &channel.id, renamed("app", None))
        .await
        .unwrap();
    assert_eq!(placement(&fixture, channel.coordinator).1, Some(folder));
    let data_dir = lock(&fixture.hub.registry).data_dir().to_path_buf();
    for slug in ["web", "app"] {
        assert!(!data_dir.join("channels").join(slug).exists(), "{slug}");
    }
}
