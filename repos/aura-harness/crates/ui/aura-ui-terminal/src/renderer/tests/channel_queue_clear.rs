//! QUEUE's clear button, an icon on the target's row: offered while there
//! are finished merges, it asks to confirm and sends one `clear_history`
//! only on `y`; the last clear shows while the queue lists no merge.

use super::channel_queue::{press, queue_app_with_events, send_queue, zode_queue};
use super::channel_queue_head::on_target;
use super::*;
use crate::events::{HistoryClearedView, MergeQueueView, MergeStateView, UiEvent};
use crate::Icon;
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use std::time::Duration;
use tokio::sync::mpsc::Receiver;

fn app_with(queue: MergeQueueView) -> (crate::App, Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    send_queue(&mut app, queue);
    (app, rx)
}

fn drain(rx: &mut Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// What the notification on screen says, empty with none.
fn notice(app: &crate::App) -> &str {
    app.notification().map_or("", |(text, _)| text.as_str())
}

fn click_clear(app: &mut crate::App, rx: &mut Receiver<UiEvent>) {
    let rows = render_rows_sized(app, 140, 60);
    let at = on_target(&rows, Icon::TrashCan.fallback());
    drain(rx);
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn test_clearing_the_history_asks_first_and_sends_one_action_on_y() {
    let (mut app, mut rx) = app_with(zode_queue());
    click_clear(&mut app, &mut rx);
    assert!(drain(&mut rx).is_empty(), "not before y");
    assert!(notice(&app).contains("Press y to confirm"), "it asks");
    press(&mut app, KeyCode::Char('n'));
    assert!(drain(&mut rx).is_empty(), "anything else cancels");
    assert_eq!(notice(&app), "Cancelled");
    assert_eq!(app.input(), "", "the answer is not typed");

    // The notices raise the panel's bottom border over the docked target
    // row as the frames go by: by the next frame on a loaded machine it
    // covers the row. Let that time pass every run, then let the notices
    // go, as the user waits for them, before clicking again.
    app.notifications.rewind(Duration::from_millis(50));
    app.clear_notification();
    click_clear(&mut app, &mut rx);
    press(&mut app, KeyCode::Char('y'));
    let events = drain(&mut rx);
    assert!(
        matches!(
            events.as_slice(),
            [UiEvent::QueueAction { channel_id, action, id: None }]
                if channel_id == "c1" && action == "clear_history"
        ),
        "{events:?}"
    );
    assert!(app.opened_links().is_empty(), "it opens no page");
}

#[test]
fn test_only_a_queue_with_finished_merges_offers_a_clear() {
    let mut waiting = zode_queue();
    for entry in &mut waiting.entries {
        entry.state = MergeStateView::Queued;
    }
    let (mut app, _rx) = app_with(waiting.clone());
    let screen = render_rows_sized(&mut app, 140, 60).join("\n");
    assert!(!screen.contains(Icon::TrashCan.fallback()), "{screen}");
    waiting.older = 4;
    let (mut app, _rx) = app_with(waiting);
    let screen = render_rows_sized(&mut app, 140, 60).join("\n");
    assert!(
        screen.contains(Icon::TrashCan.fallback()),
        "older merges count"
    );
}

#[test]
fn test_the_last_clear_shows_who_made_it() {
    let mut queue = zode_queue();
    queue.entries.truncate(1);
    queue.cleared = Some(HistoryClearedView {
        by: "the user".to_string(),
        at: "2020-01-01T00:00:00Z".to_string(),
        merges: 12,
    });
    let (mut app, _rx) = app_with(queue.clone());
    let screen = render_rows_sized(&mut app, 140, 60).join("\n");
    assert!(
        !screen.contains("History cleared"),
        "not over a list: {screen}"
    );
    assert!(
        !screen.contains(Icon::TrashCan.fallback()),
        "nothing to clear"
    );
    queue.entries.clear();
    let (mut app, _rx) = app_with(queue);
    let rows = render_rows_sized(&mut app, 140, 60);
    let target = line_with(&rows, "Merges into main");
    let cleared = line_with(&rows, "History cleared by");
    assert!(
        cleared < target,
        "the note on top, the target docked under it"
    );
    let since = line_with(&rows, "No merges since");
    assert!(cleared < since && since < target);
}
