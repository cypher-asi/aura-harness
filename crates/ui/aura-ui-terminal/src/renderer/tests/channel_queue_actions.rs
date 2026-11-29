//! QUEUE's actions on an entry (queue again, run next, cancel, let it
//! run) as muted links on its first row while it is lit, and as the keys
//! `r`, `x` and `u` on the highlighted entry; and the queue's hold, a
//! link of its own above the list. Each sends a change, not a page.

use super::channel_queue::{
    focus_side, press, queue_app_with_events, resting_queue_app, send_queue, zode_queue,
};
use super::*;
use crate::events::{MergeQueueView, MergeStateView, UiEvent};
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};

fn app_with(queue: MergeQueueView) -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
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

fn click(app: &mut crate::App, rows: &[String], text: &str) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at(rows, text));
}

fn actions(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> Vec<(String, Option<String>)> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::QueueAction {
                channel_id,
                action,
                id,
            } if channel_id == "c1" => Some((action, id)),
            _ => None,
        })
        .collect()
}

/// `#zode`'s queue with its newest entry waiting and parked, its second
/// waiting, and the queue held.
fn waiting_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[0].state = MergeStateView::Queued;
    queue.entries[0].parked = true;
    queue.entries[2].state = MergeStateView::Queued;
    queue.paused = Some("COO2: main is being fixed".to_string());
    queue
}

#[test]
fn test_a_lit_entry_shows_its_actions_and_a_click_sends_them() {
    let (mut app, mut rx) = app_with(zode_queue());
    let mut rest = resting_queue_app();
    send_queue(&mut rest, zode_queue());
    let screen = render_rows_sized(&mut rest, 140, 60).join("\n");
    assert!(!screen.contains("requeue"), "nothing at rest: {screen}");

    let rows = render_rows_sized(&mut app, 140, 60);
    let (x, y) = at(&rows, "fix/escapes");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y + 1));
    let rows = render_rows_sized(&mut app, 140, 60);
    let title = line_with(&rows, "escapes");
    assert!(
        rows[title].contains("requeue") && rows[title].contains("RE36"),
        "{}",
        rows[title]
    );
    click(&mut app, &rows, "requeue");
    click(&mut app, &rows, "Hold the queue");
    assert_eq!(
        actions(&mut rx),
        [
            ("requeue".to_string(), Some("q2".to_string())),
            ("hold".to_string(), None)
        ]
    );
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_a_narrow_row_keeps_what_fits_and_a_held_queue_resumes() {
    let (mut app, mut rx) = app_with(waiting_queue());
    let rows = render_rows_sized(&mut app, 140, 60);
    let screen = rows.join("\n");
    assert!(screen.contains("Held by COO2"), "{screen}");
    // The parked entry is highlighted: the side panel is narrow, so it
    // keeps its first action and its code.
    let parked = line_with(&rows, "lexer");
    assert!(rows[parked].contains("let run") && rows[parked].contains("RE36"));
    // The waiting one under the pointer gives up its code for both.
    let (x, y) = at(&rows, "docs/readme");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    let rows = render_rows_sized(&mut app, 140, 60);
    let waiting = line_with(&rows, "readme");
    assert!(
        rows[waiting].contains("run next · cancel"),
        "{}",
        rows[waiting]
    );
    click(&mut app, &rows, "let run");
    click(&mut app, &rows, "cancel");
    click(&mut app, &rows, "Resume the queue");
    assert_eq!(
        actions(&mut rx),
        [
            ("unpark".to_string(), Some("q3".to_string())),
            ("cancel".to_string(), Some("q1".to_string())),
            ("resume".to_string(), None)
        ]
    );
}

#[test]
fn test_r_x_and_u_run_the_highlighted_entrys_actions() {
    let (mut app, mut rx) = app_with(waiting_queue());
    focus_side(&mut app);
    render_rows_sized(&mut app, 140, 60);
    for key in ['u', 'r', 'x'] {
        press(&mut app, KeyCode::Char(key));
    }
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('r'));
    press(&mut app, KeyCode::Char('x'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('x'));
    let q = |id: &str| Some(id.to_string());
    assert_eq!(
        actions(&mut rx),
        [
            ("unpark".to_string(), q("q3")),
            ("prioritize".to_string(), q("q3")),
            ("cancel".to_string(), q("q3")),
            ("requeue".to_string(), q("q2")),
            ("cancel".to_string(), q("q1")),
        ],
        "a failed merge has nothing to cancel"
    );
    assert!(app.input().is_empty(), "the keys are not typed");
}
