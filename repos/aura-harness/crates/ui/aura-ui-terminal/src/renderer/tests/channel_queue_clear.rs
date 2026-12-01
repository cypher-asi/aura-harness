//! QUEUE's `Clear the history`: offered while there are finished merges,
//! it asks to confirm and sends one `clear_history` only on `y`; the last
//! clear shows above the list.

use super::channel_queue::{press, queue_app_with_events, send_queue, zode_queue};
use super::*;
use crate::events::{HistoryClearedView, MergeQueueView, MergeStateView, UiEvent};
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use tokio::sync::mpsc::Receiver;

fn app_with(queue: MergeQueueView) -> (crate::App, Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    send_queue(&mut app, queue);
    (app, rx)
}

fn drain(rx: &mut Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn click_clear(app: &mut crate::App, rx: &mut Receiver<UiEvent>) {
    let rows = render_rows_sized(app, 140, 60);
    let row = line_with(&rows, "Clear the history");
    let x = u16::try_from(char_column(&rows[row], "Clear the history")).unwrap_or_default();
    drain(rx);
    let y = u16::try_from(row).unwrap_or_default();
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), (x, y));
}

#[test]
fn test_clearing_the_history_asks_first_and_sends_one_action_on_y() {
    let (mut app, mut rx) = app_with(zode_queue());
    click_clear(&mut app, &mut rx);
    assert!(drain(&mut rx).is_empty(), "not before y");
    press(&mut app, KeyCode::Char('n'));
    assert!(drain(&mut rx).is_empty(), "anything else cancels");
    assert_eq!(app.input(), "", "the answer is not typed");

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
    assert!(!screen.contains("Clear the history"), "{screen}");
    waiting.older = 4;
    let (mut app, _rx) = app_with(waiting);
    let screen = render_rows_sized(&mut app, 140, 60).join("\n");
    assert!(screen.contains("Clear the history"), "older merges count");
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
    let rows = render_rows_sized(&mut app, 140, 60);
    let cleared = line_with(&rows, "History cleared by the");
    assert!(cleared < line_with(&rows, "lexer"), "above the list");
    assert!(
        !rows.join("\n").contains("Clear the history"),
        "nothing to clear"
    );
    queue.entries.clear();
    let (mut app, _rx) = app_with(queue);
    let screen = render_rows_sized(&mut app, 140, 60).join("\n");
    assert!(
        screen.contains("No merges since"),
        "{screen}"
    );
}
