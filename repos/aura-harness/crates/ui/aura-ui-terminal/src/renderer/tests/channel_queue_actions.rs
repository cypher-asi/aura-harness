//! QUEUE's actions, RUS207's: an entry's (requeue a failed merge;
//! prioritize or cancel a waiting one, and unpark a parked one too; none
//! for a running or merged one) as muted links on its first row while it
//! is lit, and as keys on the highlighted entry (`r` requeue, `p`
//! prioritize, `x` cancel, `u` unpark); and the queue's hold above the
//! list. Each sends exactly one `QueueAction`, the queue's own with no
//! id, and opens no page.

use super::channel_queue::{
    focus_side, press, queue_app_with_events, resting_queue_app, send_queue, zode_queue,
};
use super::*;
use crate::events::{MergeQueueView, MergeStateView, UiEvent};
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
    drain(rx);
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at(rows, text));
    one_action(&drain(rx), text)
}

/// Press `key` on the highlighted entry: what it sent.
fn key(app: &mut crate::App, rx: &mut Receiver<UiEvent>, key: char) -> Vec<UiEvent> {
    drain(rx);
    press(app, KeyCode::Char(key));
    drain(rx)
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
    let mut rest = resting_queue_app();
    send_queue(&mut rest, zode_queue());
    let screen = render_rows_sized(&mut rest, 140, 60).join("\n");
    assert!(!screen.contains("requeue"), "nothing at rest: {screen}");
    assert!(screen.contains("Hold the queue"), "{screen}");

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
    let held = click(&mut app, &mut rx, &rows, "Hold the queue");
    assert_eq!(held, action("hold", None));
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_a_parked_entry_offers_unpark_and_a_held_queue_resumes() {
    let (mut app, mut rx) = app_with(waiting_queue());
    let rows = render_rows_sized(&mut app, 140, 60);
    let held = line_with(&rows, "Held by COO2");
    assert!(rows[held].contains("COO2: main is"), "{}", rows[held]);
    assert!(line_with(&rows, "Resume the queue") < line_with(&rows, "lexer"));
    // The parked entry is highlighted: the side panel is narrow, so it
    // keeps its first action, unpark, and its code.
    let parked = line_with(&rows, "lexer");
    assert!(rows[parked].contains("let run") && rows[parked].contains("RE36"));
    // A waiting one under the pointer gives up its code for both of its.
    let (x, y) = at(&rows, "docs/readme");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    let rows = render_rows_sized(&mut app, 140, 60);
    let waiting = line_with(&rows, "readme");
    assert!(
        rows[waiting].contains("run next · cancel"),
        "{}",
        rows[waiting]
    );
    let unparked = click(&mut app, &mut rx, &rows, "let run");
    assert_eq!(unparked, action("unpark", Some("q3")));
    let cancelled = click(&mut app, &mut rx, &rows, "cancel");
    assert_eq!(cancelled, action("cancel", Some("q1")));
    let resumed = click(&mut app, &mut rx, &rows, "Resume the queue");
    assert_eq!(resumed, action("resume", None));
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_r_p_x_and_u_run_only_what_the_highlighted_entry_offers() {
    let (mut app, mut rx) = app_with(waiting_queue());
    focus_side(&mut app);
    render_rows_sized(&mut app, 140, 60);
    let entries = [
        // Waiting and parked: unpark, prioritize and cancel.
        (
            "q3",
            [
                ('u', Some("unpark")),
                ('p', Some("prioritize")),
                ('x', Some("cancel")),
                ('r', None),
            ],
        ),
        // Failed: requeue alone.
        (
            "q2",
            [
                ('r', Some("requeue")),
                ('p', None),
                ('x', None),
                ('u', None),
            ],
        ),
        // Waiting: prioritize and cancel.
        (
            "q1",
            [
                ('p', Some("prioritize")),
                ('x', Some("cancel")),
                ('u', None),
                ('r', None),
            ],
        ),
    ];
    for (at, (id, keys)) in entries.into_iter().enumerate() {
        if at > 0 {
            press(&mut app, KeyCode::Down);
        }
        for (letter, sends) in keys {
            let events = key(&mut app, &mut rx, letter);
            match sends {
                Some(name) => assert_eq!(one_action(&events, name), action(name, Some(id))),
                None => assert!(events.is_empty(), "{letter} on {id}: {events:?}"),
            }
        }
    }
    assert!(app.input().is_empty(), "the keys are not typed");
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_running_and_merged_entries_take_no_action_keys() {
    let (mut app, mut rx) = app_with(zode_queue());
    focus_side(&mut app);
    render_rows_sized(&mut app, 140, 60);
    for entry in ["running", "merged"] {
        if entry == "merged" {
            press(&mut app, KeyCode::End);
            render_rows_sized(&mut app, 140, 60);
            assert_eq!(app.selected_channel_queue_entry(), 2);
        }
        for letter in ['r', 'p', 'x', 'u'] {
            let events = key(&mut app, &mut rx, letter);
            assert!(
                events.is_empty(),
                "{letter} on the {entry} entry: {events:?}"
            );
        }
    }
    assert!(app.input().is_empty(), "the keys are not typed");
}
