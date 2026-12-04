//! The row each group of messages in the chat opens with: an avatar box
//! in the gutter, the author's name and the time on the header row, and
//! the message under the name.

use super::channels::channels_app;
use super::*;
use crate::components::{clock_time, MessageRole};
use crate::events::{ChannelCommand, ChannelPostAuthor, ChannelPostView, MessageData, UiCommand};
use chrono::{DateTime, Local};
use std::time::{Duration, Instant};

/// Unix milliseconds `secs` seconds ago.
fn ago(secs: u64) -> u64 {
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
    now - secs * 1000
}

/// How a header shows a message sent at `at_ms`.
fn shown_time(at_ms: u64) -> String {
    let at = DateTime::from_timestamp_millis(i64::try_from(at_ms).unwrap()).unwrap();
    clock_time(&at.with_timezone(&Local), &Local::now())
}

/// [`channels_app`] on the coordinator's chat: the user's question from
/// four minutes ago, the coordinator's answer, then a member's post.
fn answered_channel_chat() -> (crate::App, [u64; 3]) {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    let times = [ago(240), ago(210), ago(120)];
    app.process_command(UiCommand::LoadConversation(vec![
        MessageData {
            timestamp_ms: Some(times[0]),
            ..MessageData::new(MessageRole::User, "where are we?")
        },
        MessageData {
            timestamp_ms: Some(times[1]),
            ..MessageData::new(MessageRole::Assistant, "halfway through the release")
        },
    ]));
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "wk".to_string(),
            code: Some("WK1".to_string()),
            name: "Worker".to_string(),
        },
        text: "the parser is fixed".to_string(),
        at_ms: times[2],
        ..ChannelPostView::default()
    };
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![post],
    }));
    (app, times)
}

/// The text of `width` cells of row `y` from column `x`.
fn cells(buffer: &ratatui::buffer::Buffer, (x, y): (u16, u16), width: u16) -> String {
    (x..x + width).map(|x| buffer[(x, y)].symbol()).collect()
}

#[test]
fn each_author_opens_with_an_avatar_box_their_name_and_time_then_the_text() {
    let (mut app, times) = answered_channel_chat();
    let buffer = render_buffer(&mut app, 120);
    let gutter = crate::view::chat::AVATAR_GUTTER;
    let authors = [
        ("You", "where are we?", times[0]),
        ("Coordinator", "halfway through the release", times[1]),
        ("WK1", "the parser is fixed", times[2]),
    ];
    for (name, text, at_ms) in authors {
        let header = format!("{name} {}", shown_time(at_ms));
        let y = row_of(&buffer, &header);
        let (x, _) = find_cell(&buffer, y, &header).expect("the header");
        // The box sits at the gutter's left, a blank or two from the name.
        let column = x - gutter;
        assert_eq!(cells(&buffer, (column, y), 6), "╭──╮  ", "{name}'s top");
        assert_eq!(
            cells(&buffer, (column, y + 1), 6),
            "╰──╯  ",
            "{name}'s bottom"
        );
        // The text starts under the name, not under the box.
        assert_eq!(
            find_cell(&buffer, y + 1, text).map(|(at, _)| at),
            Some(x),
            "{name}"
        );
    }
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(
        !screen.contains("→ where"),
        "no prompt before the user's text"
    );
}

#[test]
fn the_name_is_in_the_chats_text_and_the_time_in_secondary_neither_bold() {
    let (mut app, times) = answered_channel_chat();
    let buffer = render_buffer(&mut app, 120);
    let theme = test_theme();
    let time = shown_time(times[1]);
    let header = format!("Coordinator {time}");
    let y = row_of(&buffer, &header);
    let (x, _) = find_cell(&buffer, y, &header).expect("the header");
    let name = u16::try_from("Coordinator".len()).unwrap();
    let width = u16::try_from(header.chars().count()).unwrap();
    for column in x..x + width {
        let cell = &buffer[(column, y)];
        if cell.symbol().trim().is_empty() {
            continue;
        }
        let want = if column < x + name {
            theme.colors.text
        } else {
            theme.colors.secondary
        };
        assert_eq!(cell.fg, want, "{:?} at {column}", cell.symbol());
        assert!(!cell.modifier.contains(Modifier::BOLD));
    }
    let border = buffer[(x - crate::view::chat::AVATAR_GUTTER, y)].fg;
    assert_eq!(border, theme.colors.faint, "the box is drawn as chrome");
}

#[test]
fn a_header_due_to_change_draws_the_screen_again_once() {
    let (mut app, _) = answered_channel_chat();
    render_rows(&mut app, 120);
    // Today's times take their date at midnight.
    let due = app.chat.time_due.expect("a header on screen that changes");
    let left = due.saturating_duration_since(Instant::now());
    assert!(left <= Duration::from_secs(24 * 3600), "{left:?}");

    app.take_redraw();
    app.chat.time_due = Some(Instant::now() + Duration::from_secs(60));
    app.tick();
    assert!(!app.take_redraw(), "not before it is due");
    app.chat.time_due = Some(Instant::now() - Duration::from_secs(1));
    app.tick();
    assert!(app.take_redraw(), "once it is due");
    app.tick();
    assert!(
        !app.take_redraw(),
        "once, until the next draw notes the next"
    );
}
