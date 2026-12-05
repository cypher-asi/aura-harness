//! The chat's gap at each end, inside what scrolls: scrolled to the top,
//! a blank row heads the body over the first message; at the end, the
//! last line sits a blank row over the body's last. Scrolled partway the
//! text runs on to the body's edges, under the header and down on the
//! input, as the gaps scroll away with the rows next to them. The
//! TERMINAL tab keeps none: its output runs down to its prompt.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::UiCommand;

const SENT: &str = "fix the login bug";

/// A chat of 40 notes.
fn notes() -> crate::App {
    let mut app = crate::App::new();
    for i in 0..40 {
        app.add_message(Message::new(
            MessageRole::Assistant,
            &format!("note {i:02}"),
        ));
    }
    app
}

/// [`notes`] scrolled up from its end, then [`SENT`] typed and sent with
/// Enter, then scrolled back to the end with End: the sent message heads
/// the view until then (`sent_to_top.rs`).
fn sent_from_scrolled_up() -> crate::App {
    let mut app = notes();
    render_rows_sized(&mut app, 100, 40);
    app.scroll_up(12);
    let screen = render_rows_sized(&mut app, 100, 40).join("\n");
    assert!(screen.contains("lines below"), "scrolled up:\n{screen}");
    submit_message(&mut app, SENT);
    render_rows_sized(&mut app, 100, 40);
    app.scroll_chat_to_bottom();
    app
}

/// The body's rows the chat's text may take, top and bottom, as screen
/// rows; and the first and last of them anything is drawn on, within the
/// text column and the avatars' gutter left of it.
fn inked_rows(app: &crate::App, rows: &[String]) -> ((usize, usize), Option<(usize, usize)>) {
    let text = app.areas.chat_text.expect("the chat is drawn");
    let (top, bottom) = (usize::from(text.y), usize::from(text.bottom()) - 1);
    let gutter = crate::view::chat::AVATAR_GUTTER;
    let columns = usize::from(text.x.saturating_sub(gutter))..usize::from(text.right());
    let inked = |y: &usize| {
        let row: Vec<char> = rows[*y].chars().collect();
        row.get(columns.clone())
            .is_some_and(|cells| cells.iter().any(|c| *c != ' '))
    };
    let first = (top..=bottom).find(inked);
    let last = (top..=bottom).rev().find(inked);
    ((top, bottom), first.zip(last))
}

#[test]
fn scrolled_to_the_top_a_gap_heads_the_first_message() {
    let mut app = notes();
    render_rows_sized(&mut app, 100, 40);
    app.scroll_chat_to_top();
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((top, _), inked) = inked_rows(&app, &rows);
    let (first, _) = inked.expect("the chat shows");
    assert_eq!(
        first,
        top + 1,
        "one blank row over the first note:\n{screen}"
    );
    // The agent's header heads the first note.
    assert_eq!(line_with(&rows, "note 00"), top + 2, "{screen}");

    // There is nothing further up to scroll into.
    app.scroll_up(5);
    let again = render_rows_sized(&mut app, 100, 40);
    assert_eq!(again, rows, "scrolling up at the top moves nothing");
}

#[test]
fn scrolled_partway_the_text_runs_up_to_the_header_and_down_to_the_input() {
    let mut app = notes();
    render_rows_sized(&mut app, 100, 40);
    app.scroll_chat_to_top();
    render_rows_sized(&mut app, 100, 40);
    // One row down from the top: the gap has scrolled away under the
    // header, and the first note's header is on the body's first row.
    app.scroll_down(1);
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((top, _), inked) = inked_rows(&app, &rows);
    assert_eq!(inked.map(|(first, _)| first), Some(top), "{screen}");
    assert_eq!(line_with(&rows, "note 00"), top + 1, "{screen}");

    // One row up from the end: the gap under the end has scrolled away
    // under the input, and the last note is on the body's last row.
    app.scroll_chat_to_bottom();
    render_rows_sized(&mut app, 100, 40);
    app.scroll_up(1);
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((_, bottom), inked) = inked_rows(&app, &rows);
    assert_eq!(inked.map(|(_, last)| last), Some(bottom), "{screen}");
    assert_eq!(line_with(&rows, "note 39"), bottom, "{screen}");
    assert!(
        !screen.contains("lines below"),
        "a blank row is no line below:\n{screen}"
    );

    // Further up, the text still runs down to the input, and only the
    // rows of text under it are counted.
    app.scroll_up(2);
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    assert_eq!(line_with(&rows, "note 38"), bottom, "{screen}");
    assert!(screen.contains("↓ 2 lines below"), "{screen}");
}

#[test]
fn scrolled_to_the_end_a_gap_is_under_the_last_message() {
    let mut app = notes();
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((_, bottom), inked) = inked_rows(&app, &rows);
    let (_, last) = inked.expect("the chat shows");
    assert_eq!(last, bottom - 1, "one blank row over the input:\n{screen}");
    assert_eq!(line_with(&rows, "note 39"), bottom - 1, "{screen}");
    assert!(!screen.contains("lines below"), "{screen}");

    // There is nothing further down to scroll into.
    app.scroll_chat_rows(-5);
    let again = render_rows_sized(&mut app, 100, 40);
    assert_eq!(again, rows, "scrolling down at the end moves nothing");
}

#[test]
fn a_short_chat_sits_a_gap_under_the_top() {
    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, SENT));
    app.add_message(Message::new(MessageRole::Assistant, "short reply"));
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((top, bottom), inked) = inked_rows(&app, &rows);
    let (first, last) = inked.expect("the chat shows");
    assert_eq!(first, top + 1, "the sent message under the gap:\n{screen}");
    assert!(rows[first].contains("▀▀▀▀"), "{screen}");
    assert!(last < bottom, "the rest is blank below the end:\n{screen}");
    assert!(!screen.contains("lines below"), "{screen}");
}

#[test]
fn a_sent_message_scrolled_to_the_end_sits_a_gap_over_the_bottom() {
    let mut app = sent_from_scrolled_up();
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    assert_eq!(app.scroll_offset(), 0, "at the end");
    let ((_, bottom), inked) = inked_rows(&app, &rows);
    assert_eq!(inked.map(|(_, last)| last), Some(bottom - 1), "{screen}");
    // The working line under it ends the chat, a gap over the input.
    assert!(rows[bottom - 1].contains("Thinking"), "{screen}");
    assert!(line_with(&rows, SENT) < bottom - 1, "{screen}");
    assert!(
        screen.contains("note 39"),
        "the history above it:\n{screen}"
    );
    assert!(!screen.contains("lines below"), "{screen}");
}

#[test]
fn a_streaming_reply_runs_a_gap_over_the_bottom() {
    let mut app = sent_from_scrolled_up();
    app.process_command(UiCommand::StartStreaming);
    for i in 0..40 {
        let text = if i == 0 {
            "line 00".to_string()
        } else {
            format!("\n\nline {i:02}")
        };
        app.process_command(UiCommand::AppendText(text));
        let rows = render_rows_sized(&mut app, 100, 40);
        let screen = rows.join("\n");
        let ((_, bottom), inked) = inked_rows(&app, &rows);
        assert_eq!(inked.map(|(_, last)| last), Some(bottom - 1), "{screen}");
        let line = line_with(&rows, &format!("line {i:02}"));
        assert!(line < bottom, "line {i:02} on screen:\n{screen}");
        assert!(!screen.contains("lines below"), "{screen}");
    }
}

#[test]
fn the_terminal_tab_runs_flush_from_its_top_to_its_prompt() {
    let mut app = app_with_model(None);
    app.set_shell_prompt("[u@h d]$ ");
    // `$` opens the TERMINAL tab, where the rest are typed as they are.
    for command in ["$echo 0", "echo 1", "echo 2"] {
        submit_message(&mut app, command);
        app.process_command(UiCommand::Complete);
    }
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    assert_eq!(app.chat_tab(), crate::app::ChatTab::Terminal, "{screen}");
    let text = app.areas.chat_text.expect("the output is drawn");
    let first = line_with(&rows, "[u@h d]$ echo 0");
    assert_eq!(first, usize::from(text.y), "no gap over it:\n{screen}");
    let last = line_with(&rows, "[u@h d]$ echo 2");
    let prompt = rows
        .iter()
        .rposition(|row| row.contains("[u@h d]$ "))
        .expect("the prompt");
    assert_eq!(prompt, last + 1, "the prompt right under it:\n{screen}");
}

#[test]
fn the_hosted_chat_gets_the_text_column() {
    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, SENT));
    app.set_host_chat(true);
    render_rows_sized(&mut app, 120, 40);
    let text = app.areas.chat_text.expect("the chat is drawn");
    let view = app.chat_view().expect("the chat is handed over");
    assert_eq!(view.text, text, "the grid's column, padding and all");
    assert!(view.text.x > view.body.x && view.text.right() < view.body.right());
}
