//! Renaming a channel through its edit form (`UiEvent::UpdateChannel`):
//! a refused slug goes back to the form, a free one renames the channel.

use super::*;
use aura_ui::events::ChannelCommand;

fn create(slug: &str) -> UiEvent {
    UiEvent::CreateChannel {
        slug: slug.to_string(),
        title: String::new(),
        description: String::new(),
        project_id: None,
        placement: aura_ui::host::PlacementView::Local,
        working_folder: None,
        target_branch: None,
        repo: aura_ui::events::ChannelRepoSetup::None,
    }
}

/// What the edit form sends to rename channel `channel_id` to `slug`.
fn rename(channel_id: &str, slug: &str) -> UiEvent {
    UiEvent::UpdateChannel {
        channel_id: channel_id.to_string(),
        slug: slug.to_string(),
        title: "Renamed".to_string(),
        description: String::new(),
        project_id: None,
        placement: aura_ui::host::PlacementView::Local,
        working_folder: None,
        target_branch: None,
    }
}

#[tokio::test]
async fn a_taken_slug_goes_back_to_the_form_and_a_free_one_renames_the_channel() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    for slug in ["site", "docs"] {
        handle_ui_event(&mut state, create(slug), &links).await;
    }
    let store = fixture.hub.channels.as_ref().unwrap();
    let site = store.by_slug("site").unwrap().unwrap();
    let _ = drain(&mut commands);

    handle_ui_event(&mut state, rename(&site.id, "docs"), &links).await;
    let sent = drain(&mut commands);
    assert!(
        sent.iter().any(|(_, command)| matches!(
            command,
            UiCommand::Channel(ChannelCommand::SlugRefused { channel_id, slug, reason })
                if *channel_id == site.id
                    && slug == "docs"
                    && reason == "#docs is another channel's slug"
        )),
        "{sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|(_, command)| matches!(command, UiCommand::ShowError(_))),
        "{sent:?}"
    );
    assert_eq!(
        store.get(&site.id).unwrap(),
        Some(site.clone()),
        "unchanged"
    );

    handle_ui_event(&mut state, rename(&site.id, "web"), &links).await;
    let sent = drain(&mut commands);
    assert!(
        sent.iter().any(|(_, command)| matches!(
            command,
            UiCommand::SetChannels(list)
                if list.iter().any(|c| c.id == site.id && c.slug == "web" && c.title == "Renamed")
        )),
        "{sent:?}"
    );
    let renamed = store.by_slug("site").unwrap().unwrap();
    assert_eq!(
        (renamed.id.as_str(), renamed.slug.as_str()),
        (site.id.as_str(), "web")
    );
}
