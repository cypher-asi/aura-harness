//! The name on a message's header in the chat the window draws, and the
//! avatar beside it, open the sender's chat as its MEMBERS row does; the
//! user's name opens nothing, and the text under it still selects.

use super::native_chat::click;
use super::*;
use crate::chat::hits::{ChatHit, SpotKind};
use crate::chat::select::Mark;
use crate::geom::Point;
use aura_ui::events::{
    AgentSummary, ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary, MessageData,
    MessageRole,
};
use aura_ui_terminal::view::chat::Element;

/// `#zode` open on its coordinator `a1`'s chat: the user's question,
/// then a post of its member `RE37` (`re37`).
fn channel_chat() -> Stage {
    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer {code}"),
        code: Some(code.into()),
        ..AgentSummary::default()
    };
    let mut stage = stage();
    stage.seed(false);
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "re37".into(),
            code: Some("RE37".into()),
            name: "rust-engineer RE37".into(),
        },
        text: "the parser is fixed".into(),
        at_ms: now + 1000,
        ..ChannelPostView::default()
    };
    stage.shell.commands([
        UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "a1".into(),
            members: vec![member("a1", "CO1"), member("re37", "RE37")],
            ..ChannelSummary::default()
        }]),
        UiCommand::ShowMessage(MessageData::new(MessageRole::User, "where are we?")),
    ]);
    stage.shell.tabs.front_mut().tui.open_channel_by_id("c1");
    stage
        .shell
        .commands([UiCommand::Channel(ChannelCommand::SetPosts {
            channel_id: "c1".into(),
            posts: vec![post],
        })]);
    stage.draw();
    stage.draw();
    stage
}

fn on_screen(stage: &Stage) -> &str {
    stage.shell.tabs.front().tui.active_agent_id()
}

/// The id of the block headed by `sender`, and the link its name is.
fn headed(stage: &Stage, sender: &str) -> (u64, Option<usize>) {
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    view.doc
        .blocks
        .iter()
        .find_map(|block| match block.elements.first() {
            Some(Element::Header {
                sender: by, link, ..
            }) if by == sender => Some((block.id, *link)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no header of {sender}"))
}

/// The middle of the avatars' column, across the window, from the one
/// spot an avatar that links is.
fn avatar_x(stage: &Stage) -> f32 {
    (stage.shell.painter.chat().painted_spots().iter())
        .flat_map(|(_, spots)| spots.iter())
        .find(|spot| matches!(spot.kind, SpotKind::Avatar { .. }))
        .map(|spot| (spot.rect[0] + spot.rect[2]) / 2.0)
        .expect("an avatar that links")
}

/// Where the name `sender` is, and the avatar beside it, at the same
/// height: the avatar is as tall as two lines from the name's top.
fn name_and_avatar(stage: &Stage, sender: &str) -> (Point, Point) {
    let (block, link) = headed(stage, sender);
    let name = (stage.shell.painter.chat())
        .find(|hit| match (*hit, link) {
            (ChatHit::Link { block: b, link: l }, Some(link)) => (b, l) == (block, link),
            (
                ChatHit::Text {
                    block: b,
                    element: 0,
                    part: 0,
                    ..
                },
                None,
            ) => b == block,
            _ => false,
        })
        .expect("the name");
    (name, Point::new(avatar_x(stage), name.y))
}

#[test]
fn clicking_a_members_name_opens_its_chat() {
    let mut stage = channel_chat();
    assert_eq!(on_screen(&stage), "a1");
    let (name, _) = name_and_avatar(&stage, "RE37");
    click(&mut stage, name);
    assert_eq!(on_screen(&stage), "re37");
    let asked = stage.asked();
    assert!(
        asked.iter().any(|event| event.contains("\"re37\"")),
        "{asked:?}"
    );
    assert!(stage.shell.tabs.front().tui.opened_links().is_empty());
}

#[test]
fn clicking_a_members_avatar_opens_its_chat() {
    let mut stage = channel_chat();
    let (_, avatar) = name_and_avatar(&stage, "RE37");
    click(&mut stage, avatar);
    assert_eq!(on_screen(&stage), "re37");
}

#[test]
fn the_pointer_on_an_avatar_is_a_hand_and_lights_the_name() {
    let mut stage = channel_chat();
    let (block, link) = headed(&stage, "RE37");
    let (_, avatar) = name_and_avatar(&stage, "RE37");
    stage.shell.pointer_moved(avatar);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    assert_eq!(
        stage.shell.chat_link_hover(),
        link.map(|link| (block, link))
    );
}

#[test]
fn the_users_name_and_avatar_open_nothing() {
    let mut stage = channel_chat();
    assert_eq!(headed(&stage, "You").1, None, "no link");
    let (name, avatar) = name_and_avatar(&stage, "You");
    for at in [name, avatar] {
        stage.shell.pointer_moved(at);
        assert_ne!(stage.shell.cursor_icon(), CursorIcon::Pointer, "{at:?}");
        click(&mut stage, at);
        assert_eq!(on_screen(&stage), "a1", "{at:?}");
    }
}

#[test]
fn dragging_across_a_post_still_selects_its_text() {
    let mut stage = channel_chat();
    let (block, _) = headed(&stage, "RE37");
    let mark = |byte| Mark {
        block,
        element: 1,
        part: 0,
        byte,
    };
    let chat = stage.shell.painter.chat();
    let (from, to) = (chat.point_of(mark(0)), chat.point_of(mark(10)));
    let (from, to) = (from.expect("painted"), to.expect("painted"));
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(to);
    stage.shell.button(MouseButton::Left, false, stage.now);
    assert!(stage.shell.chat_selection().is_some(), "text selected");
    assert_eq!(on_screen(&stage), "a1");
}
