//! QUEUE's actions: each entry's (queue again, run next, cancel, let it
//! run) and the queue's hold, as links that send a change, not a page.

use super::channel_queue::{queue_app, zode_queue};
use super::*;
use crate::events::{MergeStateView, UiCommand, UiEvent};

fn app_with(
    queue: crate::events::MergeQueueView,
) -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let mut app = queue_app();
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    app.link.event_tx = Some(tx);
    app.process_command(UiCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue,
    });
    (app, rx)
}

fn click(app: &mut crate::App, rows: &[String], text: &str) {
    use crossterm::event::{MouseButton, MouseEventKind};
    let row = line_with(rows, text);
    let x = u16::try_from(char_column(&rows[row], text)).unwrap_or_default();
    let at = (x, u16::try_from(row).unwrap_or_default());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
}

fn sent(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> Vec<(String, Option<String>)> {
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

#[test]
fn test_a_failed_merge_queues_again_and_the_queue_holds_from_the_tab() {
    let (mut app, mut rx) = app_with(zode_queue());
    let rows = render_rows_sized(&mut app, 140, 60);
    let screen = rows.join("\n");
    assert!(screen.contains("Queue again"), "{screen}");
    assert!(
        !screen.contains("Run next"),
        "nothing waits but the run: {screen}"
    );
    click(&mut app, &rows, "Queue again");
    click(&mut app, &rows, "Hold the queue");
    assert_eq!(
        sent(&mut rx),
        [
            ("requeue".to_string(), Some("q2".to_string())),
            ("hold".to_string(), None)
        ]
    );
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_a_parked_entry_can_run_next_or_be_let_run_and_a_held_queue_resumes() {
    let mut queue = zode_queue();
    queue.entries[0].state = MergeStateView::Queued;
    queue.entries[0].parked = true;
    queue.paused = Some("COO2: main is being fixed".to_string());
    let (mut app, mut rx) = app_with(queue);
    let rows = render_rows_sized(&mut app, 140, 60);
    let screen = rows.join("\n");
    assert!(screen.contains("Held by COO2"), "{screen}");
    for label in ["Let it run", "Run next", "Cancel", "Resume the queue"] {
        assert!(screen.contains(label), "{label}: {screen}");
    }
    click(&mut app, &rows, "Let it run");
    click(&mut app, &rows, "Resume the queue");
    assert_eq!(
        sent(&mut rx),
        [
            ("unpark".to_string(), Some("q3".to_string())),
            ("resume".to_string(), None)
        ]
    );
}
