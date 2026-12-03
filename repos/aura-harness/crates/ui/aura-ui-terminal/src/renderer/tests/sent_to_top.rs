//! A message the user sends comes to the top of the chat, and the reply
//! streams in below it with the view still until it reaches the blank
//! blank bottom quarter; from there the chat follows the end with the
//! quarter kept.

use super::chat_view::rows_under;
use super::*;
use crate::components::{Message, MessageRole};
use crate::events::UiCommand;

const SENT: &str = "fix the login bug";

/// A chat of 40 notes scrolled up from its end, then [`SENT`] typed and
/// sent with Enter.
fn sent_from_scrolled_up() -> crate::App {
    let mut app = crate::App::new();
    for i in 0..40 {
        app.add_message(Message::new(
            MessageRole::Assistant,
            &format!("note {i:02}"),
        ));
    }
    render_rows_sized(&mut app, 100, 40);
    app.scroll_up(12);
    let screen = render_rows_sized(&mut app, 100, 40).join("\n");
    assert!(screen.contains("lines below"), "scrolled up:\n{screen}");
    submit_message(&mut app, SENT);
    app
}

/// The chat's first text row on screen.
fn first_text_row(app: &crate::App) -> usize {
    usize::from(app.areas.chat_text.expect("the chat is drawn").y)
}

#[test]
fn a_sent_message_comes_to_the_top_of_the_chat() {
    let mut app = sent_from_scrolled_up();
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    assert_eq!(app.scroll_offset(), 0, "sending follows the end");
    // Its frame's top border takes the chat's first row, a padding row
    // the next.
    let row = line_with(&rows, SENT);
    assert_eq!(row, first_text_row(&app) + 2, "{screen}");
    assert!(rows[row - 2].contains('╭'), "{screen}");
    assert!(
        !screen.contains("note 39"),
        "nothing above it shows:\n{screen}"
    );
    assert!(!screen.contains("lines below"), "{screen}");
}

#[test]
fn the_reply_streams_below_the_sent_message_until_it_reaches_the_room_below() {
    let mut app = sent_from_scrolled_up();
    let rows = render_rows_sized(&mut app, 100, 40);
    let top = line_with(&rows, SENT);
    let room = chat_room(&app);
    let height = usize::from(app.areas.chat_text.unwrap().height);
    assert_eq!(room, height / 4, "the bottom quarter of {height} rows");

    app.process_command(UiCommand::StartStreaming);
    let (mut still, mut followed) = (false, false);
    for i in 0..40 {
        let text = if i == 0 {
            "line 00".to_string()
        } else {
            format!("\n\nline {i:02}")
        };
        app.process_command(UiCommand::AppendText(text));
        let rows = render_rows_sized(&mut app, 100, 40);
        let screen = rows.join("\n");
        let (_, under) = rows_under(&rows, &format!("line {i:02}"));
        let sent = rows.iter().position(|row| row.contains(SENT));
        assert!(under >= room, "line {i:02} in the room below:\n{screen}");
        if under > room {
            assert_eq!(sent, Some(top), "the view holds still:\n{screen}");
            still = true;
        }
        if sent != Some(top) {
            assert_eq!(under, room, "it follows with the room kept:\n{screen}");
            followed = true;
        }
    }
    assert!(
        still && followed,
        "the reply outgrew the space above the room"
    );
}

#[test]
fn the_hosted_chat_gets_the_text_column_and_the_room_below() {
    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, SENT));
    app.set_host_chat(true);
    render_rows_sized(&mut app, 120, 40);
    let text = app.areas.chat_text.expect("the chat is drawn");
    let view = app.chat_view().expect("the chat is handed over");
    assert_eq!(view.text, text, "the grid's column, padding and all");
    assert!(view.text.x > view.body.x && view.text.right() < view.body.right());
    assert_eq!(usize::from(view.room), usize::from(text.height) / 4);
}
