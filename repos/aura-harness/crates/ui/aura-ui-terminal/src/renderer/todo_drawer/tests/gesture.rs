//! Scrolling a long drawer keeps its top edge where it is, and a wheel
//! gesture that starts in the drawer stays there even when the layout
//! moves under the pointer.

use super::*;
use crate::app::wheel_gesture::GESTURE_GAP;
use crate::events::{MessageData, MessageRole};
use std::time::Duration;

/// `open` open to-dos, the first in progress, then `done` finished ones.
fn list(open: usize, done: usize) -> UiCommand {
    let open = (0..open).map(|i| {
        let state = if i == 0 {
            TodoState::InProgress
        } else {
            TodoState::Pending
        };
        todo(&format!("Item {i} "), state)
    });
    let done = (0..done).map(|i| todo(&format!("Done {i} "), TodoState::Completed));
    UiCommand::SetTodos(open.chain(done).collect())
}

const HEIGHT: u16 = 60;

/// The drawer's header row and its height down to the input's border.
fn edges(app: &mut App) -> (usize, usize) {
    let rows = rows_of(app, HEIGHT);
    let (top, _) = header(&rows).expect("header");
    let (input, _) = row_with(&rows, "│ +  ").expect("the input");
    (top, input - top)
}

/// A point on the drawer's scrolled rows, as drawn.
fn on_drawer(app: &App) -> (usize, usize) {
    let rows = app.todo_scroll_rows().expect("the drawer scrolls");
    (usize::from(rows.x + 2), usize::from(rows.y + 1))
}

fn notch(app: &mut App, (column, row): (usize, usize), kind: MouseEventKind) {
    app.handle_mouse(MouseEvent {
        kind,
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: KeyModifiers::empty(),
    });
}

/// Pause the wheel for `by` on the held clock.
fn pause(app: &mut App, by: Duration) {
    let now = app.input_now();
    app.set_frame_time(Some(now + by));
}

/// Scroll the drawer down a notch at a time to its end, each notch its
/// own gesture (so nothing is held), and check after each that its top
/// edge and height did not move.
fn assert_scrolls_in_place(app: &mut App) {
    let first = edges(app);
    for _ in 0..120 {
        app.end_wheel_gesture();
        let at = on_drawer(app);
        notch(app, at, MouseEventKind::ScrollDown);
        assert_eq!(edges(app), first, "the drawer stays put while it scrolls");
    }
    for _ in 0..120 {
        app.end_wheel_gesture();
        let at = on_drawer(app);
        notch(app, at, MouseEventKind::ScrollUp);
        assert_eq!(edges(app), first);
    }
}

#[test]
fn scrolling_a_hundred_loaded_items_keeps_the_top_edge_and_height() {
    let mut app = App::new();
    app.process_command(list(100, 0));
    rows_of(&mut app, HEIGHT);
    // Two pages: the `+N more` row (one row, where items take two) is
    // among what scrolls.
    app.load_more_todos();
    rows_of(&mut app, HEIGHT);
    app.load_more_todos();
    assert_scrolls_in_place(&mut app);
}

#[test]
fn scrolling_a_hundred_item_history_keeps_the_top_edge_and_height() {
    let mut app = App::new();
    app.process_command(list(3, 100));
    app.toggle_todo_history();
    assert_scrolls_in_place(&mut app);
}

/// A chat long enough to scroll, under a drawer of 100 loaded items, on
/// a held clock: a gesture lasts as long as the test says, however long
/// the machine takes to draw between its notches.
fn chat_under_drawer() -> App {
    let mut app = App::new();
    app.hold_frame_time();
    let messages = (0..80)
        .map(|i| MessageData::new(MessageRole::Assistant, format!("line {i}")))
        .collect();
    app.process_command(UiCommand::LoadConversation(messages));
    app.process_command(list(100, 0));
    rows_of(&mut app, HEIGHT);
    while app.load_more_todos() {}
    rows_of(&mut app, HEIGHT);
    app
}

#[test]
fn a_gesture_started_in_the_drawer_never_scrolls_the_chat() {
    let mut app = chat_under_drawer();
    let at = on_drawer(&app);
    let chat = app.chat_scroll_offset();
    notch(&mut app, at, MouseEventKind::ScrollDown);
    // The list shrinks mid-gesture: the drawer would be shorter, and the
    // pointer would be over the chat.
    app.process_command(list(2, 0));
    let (top, height) = edges(&mut app);
    for _ in 0..10 {
        notch(&mut app, at, MouseEventKind::ScrollUp);
        rows_of(&mut app, HEIGHT);
    }
    assert_eq!(app.chat_scroll_offset(), chat, "the chat never scrolled");
    assert_eq!(edges(&mut app), (top, height), "held through the gesture");

    // Once the gesture ends, a pause of the gap later, the drawer takes
    // its new height, and the wheel goes where it points again.
    pause(&mut app, GESTURE_GAP);
    let (_, settled) = edges(&mut app);
    assert!(settled < height, "{settled} < {height}");
    notch(&mut app, at, MouseEventKind::ScrollUp);
    assert!(
        app.chat_scroll_offset() > chat,
        "a new gesture scrolls the chat"
    );
}

#[test]
fn a_pause_under_the_gap_keeps_the_gesture_and_one_of_the_gap_ends_it() {
    let mut app = chat_under_drawer();
    let at = on_drawer(&app);
    let chat = app.chat_scroll_offset();
    notch(&mut app, at, MouseEventKind::ScrollDown);
    app.process_command(list(2, 0));
    rows_of(&mut app, HEIGHT);
    pause(&mut app, GESTURE_GAP - Duration::from_millis(1));
    notch(&mut app, at, MouseEventKind::ScrollUp);
    rows_of(&mut app, HEIGHT);
    assert_eq!(app.chat_scroll_offset(), chat, "still the drawer's gesture");

    pause(&mut app, GESTURE_GAP);
    rows_of(&mut app, HEIGHT);
    notch(&mut app, at, MouseEventKind::ScrollUp);
    assert!(
        app.chat_scroll_offset() > chat,
        "a new gesture scrolls the chat"
    );
}

#[test]
fn a_gesture_started_in_the_chat_stays_there_over_the_drawer() {
    let mut app = chat_under_drawer();
    let drawer = on_drawer(&app);
    let chat_point = (drawer.0, 5);
    notch(&mut app, chat_point, MouseEventKind::ScrollUp);
    let chat = app.chat_scroll_offset();
    assert!(chat > 0);
    let before = app.todo_history_scroll();
    notch(&mut app, drawer, MouseEventKind::ScrollDown);
    assert_eq!(
        app.todo_history_scroll(),
        before,
        "the drawer did not take it"
    );
    assert!(
        app.chat_scroll_offset() < chat,
        "the chat scrolled back down"
    );
}
