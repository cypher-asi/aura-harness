//! The ARCHIVE section at the bottom of a channel's MEMBERS: the members
//! archived once their task was done. The highlight moves into it past
//! its header, Enter and a click show an archived member's chat, and a
//! member archived while its chat is on screen keeps it there.

use super::channel_member_chat::{app_in_channel_with_events, switch_request};
use super::*;
use crate::events::AgentSummary;

/// Member `id`, coded `code`, archived once its task was done.
fn archived(id: &str, code: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        code: Some(code.to_string()),
        name: format!("{code}: Done"),
        title: Some(format!("The task of {id}")),
        ..AgentSummary::default()
    }
}

/// [`app_in_channel_with_events`] on the coordinator, with `old` then
/// `new` archived: MEMBERS is `co`, `re` and its subagent `sb`, the
/// ARCHIVE header at index 3, then `old` (4) and `new` (5).
fn app_with_archive() -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, mut rx) = app_in_channel_with_events("co");
    let mut channels = app.channels().to_vec();
    channels[0].archived_members = vec![archived("old", "RE2"), archived("new", "RE5")];
    app.process_command(UiCommand::SetChannels(channels));
    switch_request(&mut rx);
    (dir, app, rx)
}

#[test]
fn test_archived_members_come_after_the_members_under_their_header() {
    let (_dir, app, _rx) = app_with_archive();
    assert_eq!(app.shown_channel_members(), [0, 1, 2, 3, 4, 5]);
    assert_eq!(app.channel_archive_header(), Some(3));
    assert!(
        app.channel_member_at(3).is_none(),
        "the header is no member"
    );
    let id = |index: usize| app.channel_member_at(index).map(|m| m.id.clone());
    assert_eq!(id(2).as_deref(), Some("sb"));
    assert_eq!(id(4).as_deref(), Some("old"));
    assert_eq!(id(5).as_deref(), Some("new"), "the newest last");
}

#[test]
fn test_the_highlight_moves_into_the_archive_past_its_header() {
    let (_dir, mut app, mut rx) = app_with_archive();
    app.focus = PanelFocus::Sandbox;
    app.select_channel_member(2);
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_channel_member(), 4, "over the header");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_channel_member(), 5, "clamped to the last");
    app.handle_key(key(KeyCode::Up));
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.selected_channel_member(), 2, "back over the header");
    app.handle_key(key(KeyCode::End));
    assert_eq!(app.selected_channel_member(), 5);

    app.handle_key(key(KeyCode::Enter));
    assert_eq!(switch_request(&mut rx).as_deref(), Some("new"));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("new"));
    assert!(app.channel_open(), "its chat keeps the channel open");
    // An archived member has nothing to fold or go up from.
    app.handle_key(key(KeyCode::Char(' ')));
    app.handle_key(key(KeyCode::Left));
    assert_eq!(app.selected_channel_member(), 5);
    assert_eq!(app.shown_channel_members(), [0, 1, 2, 3, 4, 5]);
}

#[test]
fn test_clicking_an_archived_member_opens_its_chat_and_the_header_does_nothing() {
    let (_dir, mut app, mut rx) = app_with_archive();
    // From row 5 down, two rows each: `co`, `re`, `sb`, then the header
    // on rows 11 and 12, `old` on 13 and 14 and `new` on 15 and 16.
    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 12));
    app.click_channel_member(85, 12);
    assert_eq!(switch_request(&mut rx), None, "the header is no member");
    app.click_channel_member(85, 13);
    assert_eq!(switch_request(&mut rx).as_deref(), Some("old"));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("old"));
    assert_eq!(app.selected_channel_member(), 4);
}

#[test]
fn test_a_member_archived_with_its_chat_on_screen_keeps_it_there() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    app.open_channel_member(1);
    assert_eq!(switch_request(&mut rx).as_deref(), Some("re"));

    // Its task is done: it moves to ARCHIVE, its subagent with it.
    let mut channels = app.channels().to_vec();
    let done = channels[0].members.remove(1);
    channels[0].members.retain(|member| member.id != "sb");
    channels[0].archived_members.push(done);
    app.process_command(UiCommand::SetChannels(channels));
    assert_eq!(app.active_agent_id(), "re");
    assert_eq!(switch_request(&mut rx), None, "its chat stays on screen");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert!(app.channel_open());
    assert_eq!(
        app.channel_member_at(app.selected_channel_member())
            .map(|m| m.id.as_str()),
        Some("re"),
        "the highlight follows it"
    );
}
