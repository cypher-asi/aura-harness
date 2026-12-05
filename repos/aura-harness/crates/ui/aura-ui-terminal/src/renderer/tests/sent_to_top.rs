//! A message the user sends comes to the top of the chat: its frame on
//! the body's first row, the gap above it there as a HISTORY jump leaves,
//! and the reply streams in below it with the view still, past the
//! bottom too. A chat too short for that keeps blank rows under its end
//! while they are needed, and none once the user scrolls away from them.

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

/// A chat of a message and its reply.
fn exchange() -> crate::App {
    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, "earlier question"));
    app.add_message(Message::new(MessageRole::Assistant, "earlier answer"));
    app
}

fn draw(app: &mut crate::App) -> Vec<String> {
    render_rows_sized(app, 100, 40)
}

/// The body's first and last text rows on screen.
fn body_rows(app: &crate::App) -> (usize, usize) {
    let text = app.areas.chat_text.expect("the chat is drawn");
    (usize::from(text.y), usize::from(text.bottom()) - 1)
}

/// The body's rows as drawn, within the text column.
fn body_text(app: &crate::App, rows: &[String]) -> Vec<String> {
    let (top, bottom) = body_rows(app);
    let text = app.areas.chat_text.expect("the chat is drawn");
    let columns = usize::from(text.x)..usize::from(text.right());
    rows[top..=bottom]
        .iter()
        .map(|row| {
            row.chars()
                .skip(columns.start)
                .take(columns.len())
                .collect()
        })
        .collect()
}

/// Whether any of the text column of `row` is drawn on.
fn inked(app: &crate::App, row: &str) -> bool {
    let text = app.areas.chat_text.expect("the chat is drawn");
    let columns = usize::from(text.x.saturating_sub(2))..usize::from(text.right()) + 2;
    let cells: Vec<char> = row.chars().collect();
    cells
        .get(columns)
        .is_some_and(|cells| cells.iter().any(|c| *c != ' '))
}

/// Stream a reply of `lines` lines, a blank row between each, drawing
/// after each and handing `each` the rows drawn.
fn stream(
    app: &mut crate::App,
    lines: std::ops::Range<usize>,
    each: &mut dyn FnMut(&mut crate::App, usize, Vec<String>),
) {
    for i in lines {
        let text = if i == 0 {
            "line 00".to_string()
        } else {
            format!("\n\nline {i:02}")
        };
        app.process_command(UiCommand::AppendText(text));
        let rows = draw(app);
        each(app, i, rows);
    }
}

/// Assert the sent message's header is on the body's first row after its
/// gap: the row above it is the body's first.
fn assert_sent_on_top(app: &crate::App, rows: &[String]) {
    let screen = rows.join("\n");
    let (top, _) = body_rows(app);
    let frame = (top..rows.len())
        .find(|y| inked(app, &rows[*y]))
        .expect("the chat shows");
    assert!(
        frame <= top + 1,
        "the sent message heads the view:\n{screen}"
    );
    assert!(
        rows[frame].contains("▀▀▀▀"),
        "its header and avatar first:\n{screen}"
    );
    assert!(line_with(rows, SENT) > frame, "{screen}");
}

#[test]
fn in_a_short_chat_the_sent_message_goes_to_the_top_with_blank_below() {
    let mut app = exchange();
    draw(&mut app);
    submit_message(&mut app, SENT);
    let rows = draw(&mut app);
    let screen = rows.join("\n");
    assert_sent_on_top(&app, &rows);
    assert!(
        !screen.contains("earlier answer"),
        "above the top:\n{screen}"
    );
    let (_, bottom) = body_rows(&app);
    assert!(!inked(&app, &rows[bottom]), "blank below:\n{screen}");
    assert!(
        !screen.contains("lines below"),
        "nothing past the blank:\n{screen}"
    );
}

#[test]
fn a_brand_new_chat_puts_the_sent_message_on_the_first_row() {
    let mut app = crate::App::new();
    submit_message(&mut app, SENT);
    let rows = draw(&mut app);
    let (top, _) = body_rows(&app);
    assert!(rows[top].contains("▀▀▀▀"), "{}", rows.join("\n"));
}

#[test]
fn in_a_long_chat_the_reply_streams_below_the_message_without_moving_it() {
    let mut app = notes();
    draw(&mut app);
    app.scroll_up(12);
    draw(&mut app);
    submit_message(&mut app, SENT);
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    let at = line_with(&rows, SENT);
    app.process_command(UiCommand::StartStreaming);
    let mut passed = false;
    stream(&mut app, 0..40, &mut |app, i, rows| {
        let screen = rows.join("\n");
        assert_eq!(line_with(&rows, SENT), at, "line {i:02}:\n{screen}");
        assert_sent_on_top(app, &rows);
        passed |= screen.contains("lines below");
    });
    assert!(passed, "the reply ran on past the bottom");
}

#[test]
fn a_scroll_while_the_reply_streams_keeps_the_rows_on_screen() {
    let mut app = notes();
    draw(&mut app);
    submit_message(&mut app, SENT);
    draw(&mut app);
    app.process_command(UiCommand::StartStreaming);
    stream(&mut app, 0..10, &mut |_, _, _| {});
    app.scroll_up(3);
    let rows = draw(&mut app);
    let before = body_text(&app, &rows);
    stream(&mut app, 10..30, &mut |app, i, rows| {
        // What was on screen stays on its row; the reply fills the blank
        // under it.
        let now = body_text(app, &rows);
        for (row, (was, is)) in before.iter().zip(&now).enumerate() {
            let kept = was.trim().is_empty() || was == is;
            assert!(kept, "line {i:02}, row {row}: {was:?} became {is:?}");
        }
    });
}

#[test]
fn scrolled_away_and_back_to_the_end_no_blank_is_left() {
    let mut app = notes();
    draw(&mut app);
    submit_message(&mut app, SENT);
    app.add_message(Message::new(MessageRole::Assistant, "done"));
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    app.scroll_chat_to_top();
    draw(&mut app);
    app.scroll_down(10_000);
    let rows = draw(&mut app);
    let screen = rows.join("\n");
    let (_, bottom) = body_rows(&app);
    // The working line under the reply ends the chat, on the input.
    assert!(inked(&app, &rows[bottom]), "no blank band:\n{screen}");
    assert!(rows[bottom].contains("Thinking"), "{screen}");
    assert!(
        screen.contains("done") && screen.contains("note 39"),
        "{screen}"
    );
}

#[test]
fn opening_a_chat_and_new_messages_still_follow_the_end() {
    let mut app = notes();
    let rows = draw(&mut app);
    let (_, bottom) = body_rows(&app);
    assert_eq!(line_with(&rows, "note 39"), bottom);
    app.add_message(Message::new(MessageRole::Assistant, "note 40"));
    let rows = draw(&mut app);
    assert_eq!(line_with(&rows, "note 40"), bottom, "{}", rows.join("\n"));
}
