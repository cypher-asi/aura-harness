//! A merge of QUEUE in full over the chat: a click on its row opens it
//! as a member's row opens that member's chat, with its run's output as
//! the session sends it; its links work there as on QUEUE.

use super::channel_queue::{open_entry, queue_app_with_events, send_queue, sent, zode_queue, TALL};
use super::*;
use crate::app::HoverTarget;
use crate::events::{ChannelCommand, RunOutput, UiCommand, UiEvent};
use crossterm::event::{MouseButton, MouseEventKind};

/// `#zode`'s queue, its merges started, on QUEUE, with the events the
/// app sends.
fn panel_app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    let mut queue = zode_queue();
    for entry in &mut queue.entries {
        entry.started_at = Some("2024-11-27T20:40:00Z".to_string());
    }
    send_queue(&mut app, queue);
    (app, rx)
}

#[test]
fn test_a_merge_opens_over_the_chat_with_its_runs_output() {
    let (mut app, mut rx) = panel_app();
    open_entry(&mut app, "escapes");
    let watched = sent(&mut rx).into_iter().find_map(|event| match event {
        UiEvent::WatchMergeRunner {
            channel_id,
            on: true,
            entry,
        } => Some((channel_id, entry)),
        _ => None,
    });
    assert_eq!(watched, Some(("c1".to_string(), Some("q2".to_string()))));
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "OUTPUT  No output kept.");

    app.process_command(UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
        channel_id: "c1".to_string(),
        entry_id: "q2".to_string(),
        output: RunOutput {
            attempt: 2,
            text: "test escapes ... FAILED\n".to_string(),
            skipped: 0,
            restart: false,
            path: Some("/work/logs/q2-2.log".to_string()),
        },
    }));
    let rows = render_rows_sized(&mut app, 140, TALL);
    let output = line_with(&rows, "OUTPUT  full log /work/logs/q2-2.log");
    assert!(rows[output + 1].contains("test escapes ... FAILED"));

    app.close_detail();
    let closed = sent(&mut rx)
        .into_iter()
        .any(|event| matches!(event, UiEvent::WatchMergeRunner { on: false, .. }));
    assert!(closed, "closing stops the output");
}

#[test]
fn test_the_panels_action_does_what_it_says_on_queue() {
    let (mut app, mut rx) = panel_app();
    open_entry(&mut app, "escapes");
    let rows = render_rows_sized(&mut app, 140, TALL);
    let y = line_with(&rows, "Queue again");
    let x = u16::try_from(char_column(&rows[y], "Queue again")).unwrap_or(0);
    let at = (x + 1, u16::try_from(y).unwrap_or(0));
    mouse_at(&mut app, MouseEventKind::Moved, at);
    assert!(matches!(app.hover(), Some(HoverTarget::MergeEntryLink(_))));
    let _ = sent(&mut rx);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let requeued = sent(&mut rx).into_iter().any(|event| {
        matches!(
            event,
            UiEvent::QueueAction { action, id, .. } if action == "requeue" && id.as_deref() == Some("q2")
        )
    });
    assert!(requeued);
}

#[test]
fn test_a_merge_gone_from_the_queue_says_so() {
    let (mut app, _rx) = panel_app();
    open_entry(&mut app, "escapes");
    let mut queue = zode_queue();
    queue.entries.retain(|entry| entry.id != "q2");
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "MERGE Q2");
    line_with(&rows, "q2 is no longer in the queue.");
}
