//! QUEUE's actions, RUS207's: an entry's (requeue a failed merge;
//! prioritize or cancel a waiting one, and unpark a parked one too; none
//! for a running or merged one) as muted links on its first row while the
//! pointer is on it; and the queue's hold, an icon button on the target's
//! row. Each sends
//! exactly one `QueueAction`, the queue's own with no id, and opens no
//! page. Letters are the input's.

use super::channel_queue::{press, queue_app, queue_app_with_events, send_queue, zode_queue};
use super::channel_queue_head::on_target;
use super::*;
use crate::events::{MergeQueueView, MergeStateView, UiEvent};
use crate::Icon;
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use tokio::sync::mpsc::Receiver;

fn app_with(queue: MergeQueueView) -> (crate::App, Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    send_queue(&mut app, queue);
    (app, rx)
}

/// Where `text` starts on the first row showing it.
fn at(rows: &[String], text: &str) -> (u16, u16) {
    let row = line_with(rows, text);
    let x = u16::try_from(char_column(&rows[row], text)).unwrap_or_default();
    (x, u16::try_from(row).unwrap_or_default())
}

/// What `rx` was sent since it was last read.
fn drain(rx: &mut Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// The one event `events` holds, as the action and entry id of the
/// `QueueAction` for `#zode` it must be.
fn one_action(events: &[UiEvent], what: &str) -> (String, Option<String>) {
    match events {
        [UiEvent::QueueAction {
            channel_id,
            action,
            id,
        }] if channel_id == "c1" => (action.clone(), id.clone()),
        _ => panic!("{what}: exactly one QueueAction, not {events:?}"),
    }
}

/// Click `text` on `rows`: it must send exactly one `QueueAction`.
fn click(
    app: &mut crate::App,
    rx: &mut Receiver<UiEvent>,
    rows: &[String],
    text: &str,
) -> (String, Option<String>) {
    click_at(app, rx, at(rows, text), text)
}

/// Click at `point`: it must send exactly one `QueueAction`.
fn click_at(
    app: &mut crate::App,
    rx: &mut Receiver<UiEvent>,
    point: (u16, u16),
    what: &str,
) -> (String, Option<String>) {
    drain(rx);
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), point);
    one_action(&drain(rx), what)
}

fn action(name: &str, id: Option<&str>) -> (String, Option<String>) {
    (name.to_string(), id.map(str::to_string))
}

/// `#zode`'s queue with its newest entry waiting and parked, its second
/// failed, its third waiting, and the queue held.
fn waiting_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[0].state = MergeStateView::Queued;
    queue.entries[0].parked = true;
    queue.entries[2].state = MergeStateView::Queued;
    queue.paused = Some("COO2: main is being fixed".to_string());
    queue
}

#[test]
fn test_a_failed_entry_offers_requeue_and_the_queue_hold() {
    let mut rest = queue_app();
    send_queue(&mut rest, zode_queue());
    let screen = render_rows_sized(&mut rest, 140, 60).join("\n");
    assert!(!screen.contains("requeue"), "nothing at rest: {screen}");
    let pause = Icon::Pause.fallback();
    assert!(screen.contains(pause), "{screen}");

    let (mut app, mut rx) = app_with(zode_queue());
    let rows = render_rows_sized(&mut app, 140, 60);
    let title = line_with(&rows, "lexer");
    assert!(!rows[title].contains("·"), "a running merge has none");
    let (x, y) = at(&rows, "fix/escapes");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y + 1));
    let rows = render_rows_sized(&mut app, 140, 60);
    let title = line_with(&rows, "escapes");
    assert!(rows[title].contains("requeue") && rows[title].contains("RE36"));
    assert!(!rows[title].contains("cancel"), "{}", rows[title]);
    let requeued = click(&mut app, &mut rx, &rows, "requeue");
    assert_eq!(requeued, action("requeue", Some("q2")));
    let held = click_at(&mut app, &mut rx, on_target(&rows, pause), "hold");
    assert_eq!(held, action("hold", None));
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_a_parked_entry_offers_unpark_and_a_held_queue_resumes() {
    let (mut app, mut rx) = app_with(waiting_queue());
    let rows = render_rows_sized(&mut app, 140, 60);
    let held = line_with(&rows, "Merges into main");
    let play = Icon::Play.fallback();
    assert!(rows[held].contains(play), "{}", rows[held]);
    let queue = app.open_channel_queue().cloned();
    let lines = super::super::channel_queue::queue_lines(queue.as_ref(), 200, &test_theme());
    let said = lines.first().map(ToString::to_string).unwrap_or_default();
    assert!(said.contains("held by COO2: main is"), "{said}");
    // The parked entry under the pointer: the side panel is narrow, so it
    // keeps its first action, unpark, and its code.
    let (x, y) = at(&rows, "feat/lexer");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    let rows = render_rows_sized(&mut app, 140, 60);
    let parked = line_with(&rows, "lexer");
    assert!(rows[parked].contains("let run") && rows[parked].contains("RE36"));
    let unparked = click(&mut app, &mut rx, &rows, "let run");
    assert_eq!(unparked, action("unpark", Some("q3")));
    // A waiting one gives up its code for both of its.
    let (x, y) = at(&rows, "docs/readme");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    let rows = render_rows_sized(&mut app, 140, 60);
    let waiting = line_with(&rows, "readme");
    assert!(
        rows[waiting].contains(" run next  cancel "),
        "{}",
        rows[waiting]
    );
    let cancelled = click(&mut app, &mut rx, &rows, "cancel");
    assert_eq!(cancelled, action("cancel", Some("q1")));
    let resumed = click_at(&mut app, &mut rx, on_target(&rows, play), "resume");
    assert_eq!(resumed, action("resume", None));
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_letters_type_into_the_input_and_run_no_action() {
    let (mut app, mut rx) = app_with(waiting_queue());
    render_rows_sized(&mut app, 140, 60);
    drain(&mut rx);
    for letter in ['r', 'p', 'x', 'u'] {
        press(&mut app, KeyCode::Char(letter));
    }
    assert_eq!(app.input(), "rpxu");
    assert!(drain(&mut rx).is_empty(), "no QueueAction");
}
