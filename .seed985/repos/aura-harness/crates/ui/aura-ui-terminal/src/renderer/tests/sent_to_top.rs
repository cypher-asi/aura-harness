//! A message the user sends comes to the top of the chat: its header on
//! the body's second row, under the gap a HISTORY jump leaves and the
//! chat's first message has scrolled to the top. Sending scrolls to the
//! chat's end, and the runway under the end (`app/runway.rs`) is as tall
//! as puts the message there. The reply streams in below it into the
//! runway, the view still, until the reply's end reaches half the body;
//! then the chat follows its end, the runway under the last line, moved
//! on by only the rows that came in. Scrolling away and back finds the
//! message on top again, as does End.

use super::chat_edge_gaps::{inked_rows, least_runway, notes, CLOCK};
use super::*;
use crate::components::{Message, MessageRole};
use crate::events::UiCommand;

const SENT: &str = "fix the login bug";

/// A chat of a message and its reply, on a pinned clock.
fn exchange() -> crate::App {
    let mut app = crate::App::new();
    app.pin_chat_clocks(CLOCK);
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

/// Assert the sent message's header is on the body's second row, the
/// body's first blank over it: the gap the chat's top has.
fn assert_sent_on_top(app: &crate::App, rows: &[String]) {
    let screen = rows.join("\n");
    let (top, _) = body_rows(app);
    let frame = (top..rows.len())
        .find(|y| inked(app, &rows[*y]))
        .expect("the chat shows");
    assert_eq!(
        frame,
        top + 1,
        "the sent message a gap under the top:\n{screen}"
    );
    assert!(
        rows[frame].contains("▀▀▀▀"),
        "its header and avatar first:\n{screen}"
    );
    assert!(line_with(rows, SENT) > frame, "{screen}");
}

/// Assert the chat's last line, `i` of the reply, sits the runway over
/// the bottom: half the body blank under it.
fn assert_on_the_runway(app: &crate::App, rows: &[String], i: usize) {
    let screen = rows.join("\n");
    let (body, inked_at) = inked_rows(app, rows);
    let last = inked_at.map(|(_, last)| last);
    assert_eq!(
        last,
        Some(body.1 - least_runway(body)),
        "line {i:02}, the runway under it:\n{screen}"
    );
    assert!(!screen.contains("lines below"), "line {i:02}:\n{screen}");
}

/// Stream a reply of 40 lines under a message just sent, a blank row
/// between each, asserting each frame: first the message stays a gap
/// under the top with the reply filling the runway under it, then, once
/// the reply reaches half the body, the chat follows the end, the runway
/// under the last line, and the message moves up by no more than the
/// rows each line adds.
fn stream_then_follow(app: &mut crate::App) {
    let at = line_with(&draw(app), SENT);
    app.process_command(UiCommand::StartStreaming);
    let (mut was, mut followed, mut held) = (Some(at), false, 0);
    stream(app, 0..40, &mut |app, i, rows| {
        let screen = rows.join("\n");
        let (_, bottom) = body_rows(app);
        let sent = rows.iter().position(|row| row.contains(SENT));
        let line = line_with(&rows, &format!("line {i:02}"));
        assert_eq!(app.scroll_offset(), 0, "line {i:02}: at the end");
        followed |= sent != Some(at);
        if followed {
            assert_on_the_runway(app, &rows, i);
            let moved = was.zip(sent).map_or(0, |(was, now)| was - now);
            assert!(moved <= 2, "line {i:02} moved it {moved} rows:\n{screen}");
        } else {
            held += 1;
            assert_sent_on_top(app, &rows);
            // The reply fills in under the message; below it is blank.
            let blank =
                (line + 1..=bottom).all(|y| !inked(app, &rows[y]) || rows[y].contains("Thinking"));
            assert!(blank, "line {i:02}, blank below:\n{screen}");
        }
        was = sent;
    });
    assert!(
        followed,
        "the chat follows once the reply reaches the runway"
    );
    assert!(
        held >= 5,
        "the reply filled in under the message first: {held}"
    );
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
    stream_then_follow(&mut app);
}

#[test]
fn a_brand_new_chat_puts_the_sent_message_a_gap_under_the_top() {
    let mut app = crate::App::new();
    app.pin_chat_clocks(CLOCK);
    submit_message(&mut app, SENT);
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    stream_then_follow(&mut app);
}

#[test]
fn in_a_long_chat_the_reply_fills_in_below_the_message_then_the_chat_follows_it() {
    let mut app = notes();
    draw(&mut app);
    submit_message(&mut app, SENT);
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    assert!(
        !rows.join("\n").contains("note 39"),
        "the history above the top"
    );
    stream_then_follow(&mut app);
}

#[test]
fn sent_while_scrolled_up_the_message_still_comes_into_view_on_top() {
    let mut app = notes();
    draw(&mut app);
    app.scroll_up(40);
    let rows = draw(&mut app);
    assert!(rows.join("\n").contains("lines below"), "scrolled up");
    submit_message(&mut app, SENT);
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    stream_then_follow(&mut app);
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
fn scrolled_away_and_back_down_the_sent_message_is_back_on_top() {
    let mut app = notes();
    draw(&mut app);
    submit_message(&mut app, SENT);
    app.add_message(Message::new(MessageRole::Assistant, "done"));
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    let at = line_with(&rows, SENT);
    // A few rows up and back, then to the top and back: the runway is
    // part of what scrolls, so the chat scrolls down as far as it went.
    app.scroll_up(3);
    let rows = draw(&mut app);
    assert_eq!(line_with(&rows, SENT), at + 3, "up 3:\n{}", rows.join("\n"));
    let rows = draw(&mut app);
    assert_eq!(line_with(&rows, SENT), at + 3, "held still");
    app.scroll_down(3);
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    app.scroll_chat_to_top();
    draw(&mut app);
    app.scroll_down(10_000);
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
    // End goes to the same end: the message on top, the working line
    // under the reply, and the runway under it.
    app.scroll_chat_to_bottom();
    let rows = draw(&mut app);
    let screen = rows.join("\n");
    assert_sent_on_top(&app, &rows);
    let (body, inked_at) = inked_rows(&app, &rows);
    let (_, last) = inked_at.expect("the chat shows");
    assert!(rows[last].contains("Thinking"), "{screen}");
    assert!(body.1 - last >= least_runway(body), "{screen}");
    assert!(screen.contains("done"), "{screen}");
}

#[test]
fn opening_a_chat_and_new_messages_still_follow_the_end() {
    let mut app = notes();
    let rows = draw(&mut app);
    let body = body_rows(&app);
    let end = body.1 - least_runway(body);
    assert_eq!(line_with(&rows, "note 39"), end);
    app.add_message(Message::new(MessageRole::Assistant, "note 40"));
    let rows = draw(&mut app);
    let screen = rows.join("\n");
    assert_eq!(line_with(&rows, "note 40"), end, "{screen}");
}

#[test]
fn a_message_that_waited_comes_to_the_top_once_it_shows() {
    let mut app = notes();
    draw(&mut app);
    app.scroll_up(40);
    let rows = draw(&mut app);
    assert!(rows.join("\n").contains("lines below"), "scrolled up");
    // Sent while the agent is busy: it waits, the chat scrolled to its
    // end, and comes to the top once the agent takes it.
    app.pin_sent_message();
    let rows = draw(&mut app);
    assert!(!rows.join("\n").contains("lines below"), "at the end");
    app.add_message(Message::new(MessageRole::User, SENT));
    let rows = draw(&mut app);
    assert_sent_on_top(&app, &rows);
}
