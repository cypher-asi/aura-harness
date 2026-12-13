//! Media previews in an agent's private chat. Only the shell and its
//! event channel participate; the test supplies the fetch result.

use super::native_chat::click;
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::{MediaFetched, MessageData, MessageRole, UiEvent};

const LINK: &str = "aura-media:1764590000000-a1b2c3/render.png";

fn preview(target: &str) -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.tabs.front_mut().tui.hold_opened_links();
    stage
        .shell
        .commands([UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            format!("[Preview]({target})"),
        ))]);
    stage.draw();
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), "a1");
    assert!(stage.shell.shown_text().contains("Preview"));
    stage
}

fn fetching() -> Stage {
    let mut stage = preview(LINK);
    let view = stage.shell.tabs.front().tui.chat_view().unwrap();
    let (id, index) = view
        .doc
        .blocks
        .iter()
        .find_map(|block| {
            block
                .links
                .iter()
                .position(|url| url.as_ref() == LINK)
                .map(|i| (block.id, i))
        })
        .expect("stored media link");
    let at = stage
        .shell
        .painter
        .chat()
        .find(|hit| matches!(*hit, ChatHit::Link {block,link} if (block,link)==(id,index)))
        .expect("a painted Preview link");
    stage.asked();
    click(&mut stage, at);
    let events = stage.asked();
    assert!(
        events.contains(&format!("{:?}", UiEvent::FetchMedia(LINK.into()))),
        "{events:?}"
    );
    assert!(stage.shell.tabs.front().tui.opened_links().is_empty());
    stage.draw();
    assert!(stage.shell.text().contains("Fetching"));
    stage
}

#[test]
fn a_fetched_preview_opens_the_image_detail() {
    let mut stage = fetching();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("render.png");
    image::RgbaImage::new(37, 23).save(&path).unwrap();
    stage.shell.commands([UiCommand::MediaFetched(MediaFetched {
        link: LINK.into(),
        result: Ok(path),
    })]);
    stage.draw();
    assert!(stage.shell.tabs.front().tui.detail_view().is_some());
    let shown = stage.shell.text();
    assert!(shown.contains("render.png"), "{shown}");
    assert!(shown.contains("Image · PNG · 37×23"), "{shown}");
}

#[test]
fn a_denied_preview_shows_the_error_and_no_image() {
    let mut stage = fetching();
    stage.shell.commands([UiCommand::MediaFetched(MediaFetched {
        link: LINK.into(),
        result: Err("access denied".into()),
    })]);
    stage.draw();
    let shown = stage.shell.text();
    assert!(shown.contains("access denied"), "{shown}");
    assert!(!shown.contains("Image · PNG"), "{shown}");
    assert!(stage
        .shell
        .tabs
        .front()
        .tui
        .image_viewer_position()
        .is_none());
}

#[test]
fn a_relative_preview_is_visibly_marked_local_only() {
    let stage = preview("renders/render.png");
    let shown = stage.shell.shown_text();
    assert!(
        shown
            .lines()
            .any(|line| line.contains("Preview") && line.contains("local only")),
        "{shown}"
    );
}
