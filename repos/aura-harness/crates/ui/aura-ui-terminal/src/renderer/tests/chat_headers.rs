//! The sender and time line over a reply of a channel's coordinator.

use super::channels::channels_app;
use super::*;
use crate::components::MessageRole;
use crate::events::{MessageData, UiCommand};
use std::time::{Duration, Instant};

/// [`channels_app`] with the coordinator's chat on screen, holding a
/// question and its answer from 3½ minutes ago.
fn answered_channel_chat() -> crate::App {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    let ago = |secs: u64| {
        let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
        Some(now - secs * 1000)
    };
    app.process_command(UiCommand::LoadConversation(vec![
        MessageData {
            timestamp_ms: ago(240),
            ..MessageData::new(MessageRole::User, "where are we?")
        },
        MessageData {
            timestamp_ms: ago(210),
            ..MessageData::new(MessageRole::Assistant, "halfway through the release")
        },
    ]));
    app
}

#[test]
fn a_coordinator_reply_shows_its_sender_and_time_above_it() {
    let mut app = answered_channel_chat();
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    let reply = rows
        .iter()
        .position(|row| row.contains("halfway through the release"))
        .unwrap_or_else(|| panic!("no reply:\n{screen}"));
    assert!(
        rows[reply - 1].contains("@ Coordinator · 3m ago"),
        "{}\n{screen}",
        rows[reply - 1]
    );
    assert_eq!(screen.matches("@ Coordinator").count(), 1, "{screen}");
}

#[test]
fn the_header_on_screen_is_one_secondary_color_with_no_bold() {
    let mut app = answered_channel_chat();
    let buffer = render_buffer(&mut app, 120);
    let header = "@ Coordinator · 3m ago";
    let y = row_of(&buffer, header);
    let (x, _) = find_cell(&buffer, y, header).expect("the header");
    let secondary = test_theme().colors.secondary;
    let width = u16::try_from(header.chars().count()).unwrap();
    for column in x..x + width {
        let cell = &buffer[(column, y)];
        if cell.symbol().trim().is_empty() {
            continue;
        }
        assert_eq!(cell.fg, secondary, "{:?} at {column}", cell.symbol());
        assert!(
            !cell.modifier.contains(Modifier::BOLD),
            "{:?} at {column}",
            cell.symbol()
        );
    }
}

#[test]
fn a_header_due_to_change_draws_the_screen_again_once() {
    let mut app = answered_channel_chat();
    render_rows(&mut app, 120);
    let due = app.chat.time_due.expect("a header on screen that changes");
    let left = due.saturating_duration_since(Instant::now()).as_secs();
    assert!((28..=31).contains(&left), "{left}s");

    app.take_redraw();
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
