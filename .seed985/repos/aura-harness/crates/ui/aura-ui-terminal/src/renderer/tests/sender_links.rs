//! The name on a message's header, and the avatar box beside it, open
//! the sender's chat when the app can open that agent, as its MEMBERS
//! row does; the user's name stays plain, and text still selects.

use super::channel_member_chat::channels_app_with_events;
use super::*;
use crate::components::MessageRole;
use crate::events::{ChannelCommand, ChannelPostAuthor, ChannelPostView, MessageData, UiCommand};
use crate::view::chat::AVATAR_GUTTER;
use crossterm::event::{MouseButton, MouseEventKind};

const WIDTH: u16 = 140;

/// Unix milliseconds `secs` seconds ago.
fn ago(secs: u64) -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap() - secs * 1000
}

/// `#zode` on its coordinator's chat: the user's question, the
/// coordinator's answer, then a post of its worker `WK7`; with the
/// events the app sends, which must be heard for an agent to come on
/// screen.
fn channel_chat() -> (crate::App, Events) {
    let (mut app, events) = channels_app_with_events();
    app.open_channel_by_id("c1");
    let said = |role, text: &str, secs| MessageData {
        timestamp_ms: Some(ago(secs)),
        ..MessageData::new(role, text)
    };
    app.process_command(UiCommand::LoadConversation(vec![
        said(MessageRole::User, "where are we?", 240),
        said(MessageRole::Assistant, "halfway through the release", 210),
    ]));
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "wk".to_string(),
            code: Some("WK7".to_string()),
            name: "Worker".to_string(),
        },
        text: "the parser is fixed".to_string(),
        at_ms: ago(120),
        ..ChannelPostView::default()
    };
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![post],
    }));
    (app, events)
}

type Events = tokio::sync::mpsc::Receiver<crate::events::UiEvent>;

/// The first cell of the header over the block whose text starts with
/// `body`: the header is the row above, at the text's left edge.
fn header_of(buffer: &ratatui::buffer::Buffer, body: &str) -> (u16, u16) {
    let y = row_of(buffer, body);
    let (x, _) = find_cell(buffer, y, body).expect("the text");
    (x, y - 1)
}

fn click(app: &mut crate::App, at: (u16, u16)) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

/// Whether the `width` cells from `at` are all underlined.
fn underlined(buffer: &ratatui::buffer::Buffer, (x, y): (u16, u16), width: u16) -> bool {
    (x..x + width).all(|x| buffer[(x, y)].modifier.contains(Modifier::UNDERLINED))
}

#[test]
fn clicking_a_members_name_opens_its_chat() {
    let (mut app, _events) = channel_chat();
    let buffer = render_buffer(&mut app, WIDTH);
    let name = header_of(&buffer, "the parser is fixed");
    assert_eq!(
        find_cell(&buffer, name.1, "WK7").map(|(x, _)| x),
        Some(name.0)
    );
    click(&mut app, (name.0 + 1, name.1));
    assert_eq!(app.active_agent_id(), "wk");
    assert!(app.opened_links().is_empty(), "never the system's opener");
}

#[test]
fn clicking_either_row_of_an_avatar_opens_its_senders_chat() {
    for below in [0, 1] {
        let (mut app, _events) = channel_chat();
        let buffer = render_buffer(&mut app, WIDTH);
        let (x, y) = header_of(&buffer, "the parser is fixed");
        let avatar = (x - AVATAR_GUTTER + 1, y + below);
        assert_eq!(buffer[avatar].symbol(), "\u{2580}", "on the avatar");
        click(&mut app, avatar);
        assert_eq!(app.active_agent_id(), "wk", "row {below} of the box");
    }
}

#[test]
fn the_name_underlines_under_the_pointer_on_it_or_on_its_avatar() {
    let (mut app, _events) = channel_chat();
    let buffer = render_buffer(&mut app, WIDTH);
    let name = header_of(&buffer, "the parser is fixed");
    assert!(!underlined(&buffer, name, 3), "plain at rest");
    for at in [(name.0 + 1, name.1), (name.0 - AVATAR_GUTTER, name.1 + 1)] {
        mouse_at(&mut app, MouseEventKind::Moved, at);
        assert!(app.hovers_link(), "{at:?}");
        let buffer = render_buffer(&mut app, WIDTH);
        assert!(underlined(&buffer, name, 3), "{at:?}");
    }
    let coordinator = header_of(&buffer, "halfway through");
    mouse_at(&mut app, MouseEventKind::Moved, coordinator);
    let buffer = render_buffer(&mut app, WIDTH);
    assert!(
        underlined(&buffer, coordinator, 11),
        "the coordinator's name"
    );
    assert!(
        !underlined(&buffer, name, 3),
        "only the one under the pointer"
    );
}

#[test]
fn the_users_name_and_avatar_open_nothing() {
    let (mut app, _events) = channel_chat();
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = header_of(&buffer, "where are we?");
    assert!(find_cell(&buffer, y, "You").is_some_and(|(at, _)| at == x));
    for at in [(x + 1, y), (x - AVATAR_GUTTER + 1, y)] {
        mouse_at(&mut app, MouseEventKind::Moved, at);
        assert!(!app.hovers_link(), "{at:?}");
        click(&mut app, at);
        assert_eq!(app.active_agent_id(), "co", "{at:?}");
        assert!(app.notifications.current().is_none(), "nothing to say");
    }
    assert!(app.opened_links().is_empty());
}

#[test]
fn dragging_across_a_message_still_selects_its_text() {
    let (mut app, _events) = channel_chat();
    let buffer = render_buffer(&mut app, WIDTH);
    let y = row_of(&buffer, "the parser is fixed");
    let (x, _) = find_cell(&buffer, y, "the parser is fixed").unwrap();
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse_at(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        (x + 9, y),
    );
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x + 9, y));
    assert!(app.selection().is_some_and(|s| !s.is_empty()));
    assert_eq!(app.active_agent_id(), "co");
}
