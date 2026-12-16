//! The chat's ends. The top's gap scrolls: scrolled to the top, a blank
//! row heads the body over the first message, and scrolled down the text
//! runs on under the header. The bottom is full bleed: no margin is kept
//! over the input or the to-do drawer, so scrolled up the text runs right
//! down to the line. The chat's end has its runway under it instead, part
//! of what scrolls: at the end, half the body or more is blank under the
//! last line (`app/runway.rs`). The TERMINAL tab keeps neither: its
//! output runs from its top down to its prompt.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::UiCommand;

/// The wall clock the chats of these tests read.
pub(super) const CLOCK: i64 = 1_790_000_000;

/// A chat of 40 notes, on a pinned clock.
pub(super) fn notes() -> crate::App {
    let mut app = crate::App::new();
    app.pin_chat_clocks(CLOCK);
    for i in 0..40 {
        app.add_message(Message::new(
            MessageRole::Assistant,
            &format!("note {i:02}"),
        ));
    }
    app
}

/// The body's rows the chat's text may take, top and bottom, as screen
/// rows; and the first and last of them anything is drawn on, within the
/// text column and the avatars' gutter left of it.
pub(super) fn inked_rows(
    app: &crate::App,
    rows: &[String],
) -> ((usize, usize), Option<(usize, usize)>) {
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

/// The rows the runway keeps blank at least, in a body `top..=bottom`.
pub(super) const fn least_runway((top, bottom): (usize, usize)) -> usize {
    (bottom + 1 - top) / crate::view::chat::RUNWAY_SHARE
}

#[test]
fn scrolled_to_the_top_a_gap_heads_the_first_message() {
    let mut app = notes();
    render_rows_sized(&mut app, 100, 40);
    app.scroll_chat_to_top();
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((top, bottom), inked) = inked_rows(&app, &rows);
    let (first, last) = inked.expect("the chat shows");
    assert_eq!(
        first,
        top + 1,
        "one blank row over the first note:\n{screen}"
    );
    // The agent's header heads the first note.
    assert_eq!(line_with(&rows, "note 00"), top + 2, "{screen}");
    assert!(
        last >= bottom - 1,
        "the text runs down to the line:\n{screen}"
    );

    // There is nothing further up to scroll into.
    app.scroll_up(5);
    let again = render_rows_sized(&mut app, 100, 40);
    assert_eq!(again, rows, "scrolling up at the top moves nothing");
}

#[test]
fn scrolled_partway_the_text_runs_from_the_header_down_to_the_line() {
    let mut app = notes();
    render_rows_sized(&mut app, 100, 40);
    app.scroll_chat_to_top();
    render_rows_sized(&mut app, 100, 40);
    // A row at a time down from the top: the text is cut on the body's
    // first and last rows, with no margin kept over the line under it.
    let mut reached = 0;
    for _ in 0..6 {
        app.scroll_down(1);
        let rows = render_rows_sized(&mut app, 100, 40);
        let screen = rows.join("\n");
        let ((top, bottom), inked) = inked_rows(&app, &rows);
        let (first, last) = inked.expect("the chat shows");
        assert!(first <= top + 1, "up to the header:\n{screen}");
        // A message's gap, one blank row, may fall on the last row.
        assert!(last >= bottom - 1, "down to the line:\n{screen}");
        reached += usize::from(last == bottom);
    }
    assert!(reached >= 3, "the body's last row takes text: {reached}");
}

#[test]
fn scrolled_up_from_the_end_the_text_reaches_the_line() {
    let mut app = notes();
    let rows = render_rows_sized(&mut app, 100, 40);
    let (body, _) = inked_rows(&app, &rows);
    // Up a body's height and more, the runway is all below the view.
    let height = body.1 + 1 - body.0;
    for up in [height, height + 1, height + 7] {
        app.scroll_chat_to_bottom();
        render_rows_sized(&mut app, 100, 40);
        app.scroll_up(up);
        let rows = render_rows_sized(&mut app, 100, 40);
        let screen = rows.join("\n");
        let ((_, bottom), inked) = inked_rows(&app, &rows);
        let (_, last) = inked.expect("the chat shows");
        assert!(last >= bottom - 1, "up {up}, down to the line:\n{screen}");
        assert!(screen.contains("lines below"), "up {up}:\n{screen}");
    }
}

#[test]
fn scrolled_to_the_end_the_runway_is_under_the_last_message() {
    let mut app = notes();
    let rows = render_rows_sized(&mut app, 100, 40);
    let screen = rows.join("\n");
    let ((top, bottom), inked) = inked_rows(&app, &rows);
    let (_, last) = inked.expect("the chat shows");
    assert_eq!(line_with(&rows, "note 39"), last, "{screen}");
    assert_eq!(
        bottom - last,
        least_runway((top, bottom)),
        "half the body blank under the end:\n{screen}"
    );
    assert!(!screen.contains("lines below"), "{screen}");

    // There is nothing further down to scroll into.
    app.scroll_chat_rows(-5);
    let again = render_rows_sized(&mut app, 100, 40);
    assert_eq!(again, rows, "scrolling down at the end moves nothing");

    // Scrolled up and back down, the runway is still there.
    app.scroll_up(20);
    render_rows_sized(&mut app, 100, 40);
    app.scroll_down(20);
    let back = render_rows_sized(&mut app, 100, 40);
    assert_eq!(back, rows, "back at the end, the runway under it");
}

#[test]
fn a_short_chat_sits_a_gap_under_the_top() {
    let mut app = crate::App::new();
    app.pin_chat_clocks(CLOCK);
    app.add_message(Message::new(MessageRole::User, "fix the login bug"));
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
fn the_terminal_tab_runs_flush_from_its_top_to_its_prompt() {
    let mut app = app_with_model(None);
    app.pin_chat_clocks(CLOCK);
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
fn the_hosted_chat_gets_the_text_column_down_to_the_line() {
    let mut app = crate::App::new();
    app.pin_chat_clocks(CLOCK);
    app.add_message(Message::new(MessageRole::User, "fix the login bug"));
    app.set_host_chat(true);
    render_rows_sized(&mut app, 120, 40);
    let text = app.areas.chat_text.expect("the chat is drawn");
    let view = app.chat_view().expect("the chat is handed over");
    assert_eq!(view.text, text, "the grid's column, padding and all");
    assert!(view.text.x > view.body.x && view.text.right() < view.body.right());
    assert_eq!(view.text.bottom(), view.body.bottom(), "no margin under it");
}
