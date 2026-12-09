//! Removing, editing, moving and sending now entries of a busy agent's
//! queue from the UI.

use super::*;
use aura_ui::events::QueuedItemView;

/// Queue `texts` behind a slow first turn of the first agent.
async fn busy_with_queue(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    agent_id: AgentId,
    texts: &[&str],
) {
    handle_ui_event(state, message(agent_id, "slow start", true), links).await;
    for text in texts {
        handle_ui_event(state, message(agent_id, text, false), links).await;
    }
}

fn queue_texts(state: &LoopState<'_>, agent_id: AgentId) -> Vec<String> {
    state
        .queued
        .views(agent_id)
        .into_iter()
        .map(|v| v.text)
        .collect()
}

fn id_of(state: &LoopState<'_>, agent_id: AgentId, text: &str) -> u64 {
    state
        .queued
        .views(agent_id)
        .into_iter()
        .find(|v| v.text == text)
        .map(|v| v.id)
        .unwrap()
}

/// The last queue the UI was shown for `agent_id`.
fn last_queue_shown(
    commands: &mut mpsc::Receiver<UiCommand>,
    agent_id: AgentId,
) -> Option<Vec<QueuedItemView>> {
    let hex = agent_id.to_hex();
    drain(commands)
        .into_iter()
        .rev()
        .find_map(|(to, c)| match c {
            UiCommand::SetQueue(items) if to.as_deref() == Some(hex.as_str()) => Some(items),
            _ => None,
        })
}

#[tokio::test]
async fn the_ui_is_shown_every_queued_entry_with_its_id() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["one", "two"]).await;
    let shown = last_queue_shown(&mut commands, first).unwrap();
    let texts: Vec<&str> = shown.iter().map(|v| v.text.as_str()).collect();
    assert_eq!(texts, ["one", "two"]);
    assert!(shown.iter().all(|v| v.editable));
    assert_ne!(shown[0].id, shown[1].id);
    fixture.gate.add_permits(3);
}

#[tokio::test]
async fn remove_queued_drops_the_entry_and_reshows_the_queue() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["one", "two"]).await;
    let id = id_of(&state, first, "one");
    drain(&mut commands);
    let remove = UiEvent::RemoveQueued {
        agent_id: first.to_hex(),
        id,
    };
    handle_ui_event(&mut state, remove, &links).await;
    assert_eq!(queue_texts(&state, first), ["two"]);
    let shown = last_queue_shown(&mut commands, first).unwrap();
    assert_eq!(shown.len(), 1);

    let id = id_of(&state, first, "two");
    let remove = UiEvent::RemoveQueued {
        agent_id: first.to_hex(),
        id,
    };
    handle_ui_event(&mut state, remove, &links).await;
    assert!(state.queued.is_empty(), "the last removal empties the map");
    assert_eq!(last_queue_shown(&mut commands, first), Some(Vec::new()));
    fixture.gate.add_permits(1);
}

/// A hub answering every attachment request with `413 PAYLOAD_TOO_LARGE`.
async fn refusing_hub() -> String {
    let refuse = || async {
        (
            axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            axum::Json(
                serde_json::json!({"error": {"code": "PAYLOAD_TOO_LARGE", "message": "secret"}}),
            ),
        )
    };
    let app = axum::Router::new().fallback(refuse);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    url
}

#[tokio::test]
async fn a_hub_refusal_blocks_image_send_before_submission() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let token: aura_exec_tools::uploads::TokenSource = Arc::new(|| Some("zos.jwt".into()));
    let hub = aura_exec_tools::uploads::HubUploads::new(&refusing_hub().await, token).unwrap();
    state.hub.inbox.upload_hub.set(hub).unwrap();
    let send = message_with_image(first, "[image 1]", true);
    handle_ui_event(&mut state, send, &links).await;
    assert!(!state.hub.is_running(first));
    assert!(state.queued.is_empty());
    let warnings = warnings_for(&mut commands, first);
    assert!(
        warnings
            .iter()
            .any(|w| w
                == "Message not sent: the hub refused the upload (HTTP 413, PAYLOAD_TOO_LARGE)"),
        "{warnings:?}"
    );
}

/// An attachment too large to stage, without depending on disk permissions.
fn oversized_file() -> aura_ui::events::Attachment {
    aura_ui::events::Attachment {
        kind: aura_ui::events::AttachmentKind::File,
        name: "large.bin".to_string(),
        media_type: "application/octet-stream".to_string(),
        data: vec![0; 11 * 1024 * 1024].into(),
        label: 1,
    }
}

#[tokio::test]
async fn staging_failure_neither_starts_a_turn_nor_changes_a_queue_entry() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    let send = UiEvent::UserMessage {
        agent_id: first.to_hex(),
        shown: true,
        text: "read [file 1]".to_string(),
        attachments: vec![oversized_file()],
    };
    handle_ui_event(&mut state, send, &links).await;
    assert!(!state.hub.is_running(first));
    assert!(state.queued.is_empty());
    assert!(warnings_for(&mut commands, first)
        .iter()
        .any(|w| w.contains("Message not sent") && w.contains("large.bin")));

    busy_with_queue(&mut state, &links, first, &["original"]).await;
    let id = id_of(&state, first, "original");
    let edit = UiEvent::EditQueued {
        agent_id: first.to_hex(),
        id,
        text: "replacement [file 1]".to_string(),
        attachments: vec![oversized_file()],
    };
    handle_ui_event(&mut state, edit, &links).await;
    assert_eq!(queue_texts(&state, first), ["original"]);
    assert_eq!(id_of(&state, first, "original"), id);
    assert!(warnings_for(&mut commands, first)
        .iter()
        .any(|w| w.contains("Queue edit not saved") && w.contains("large.bin")));
    fixture.gate.add_permits(2);
}

/// Warnings shown to `agent_id`.
fn warnings_for(commands: &mut mpsc::Receiver<UiCommand>, agent_id: AgentId) -> Vec<String> {
    let hex = agent_id.to_hex();
    drain(commands)
        .into_iter()
        .filter_map(|(to, c)| match c {
            UiCommand::ShowWarning(text) if to.as_deref() == Some(hex.as_str()) => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn unknown_ids_are_ignored_but_the_queue_is_reshown() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["one"]).await;
    drain(&mut commands);
    for event in [UiEvent::MoveQueued {
        agent_id: first.to_hex(),
        id: 9_999,
        to: 0,
    }] {
        handle_ui_event(&mut state, event, &links).await;
        let shown = drain(&mut commands);
        let hex = first.to_hex();
        assert!(
            shown
                .iter()
                .any(|(to, c)| matches!(c, UiCommand::SetQueue(_))
                    && to.as_deref() == Some(hex.as_str())),
            "the queue is reshown"
        );
        assert!(
            !shown
                .iter()
                .any(|(_, c)| matches!(c, UiCommand::ShowWarning(_))),
            "a gone entry needs no moving: {shown:?}"
        );
    }
    assert_eq!(queue_texts(&state, first), ["one"]);
    assert!(state.hub.is_running(first), "nothing was cancelled");
    fixture.gate.add_permits(2);
}

#[tokio::test]
async fn editing_or_sending_now_a_gone_entry_warns_the_agents_ui() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["one"]).await;
    drain(&mut commands);
    let edit = UiEvent::EditQueued {
        agent_id: first.to_hex(),
        id: 9_999,
        text: "x".to_string(),
        attachments: Vec::new(),
    };
    handle_ui_event(&mut state, edit, &links).await;
    assert_eq!(
        warnings_for(&mut commands, first),
        ["That message already started; your edit wasn't applied"]
    );

    let send = UiEvent::SendQueuedItemNow {
        agent_id: first.to_hex(),
        id: 9_999,
    };
    handle_ui_event(&mut state, send, &links).await;
    let warnings = warnings_for(&mut commands, first);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("nothing was sent now"), "{warnings:?}");

    assert_eq!(queue_texts(&state, first), ["one"]);
    assert!(state.hub.is_running(first), "nothing was cancelled");
    fixture.gate.add_permits(2);
}

#[tokio::test]
async fn move_queued_reorders_and_clamps() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["a", "b", "c"]).await;
    let c = id_of(&state, first, "c");
    let event = UiEvent::MoveQueued {
        agent_id: first.to_hex(),
        id: c,
        to: 0,
    };
    handle_ui_event(&mut state, event, &links).await;
    assert_eq!(queue_texts(&state, first), ["c", "a", "b"]);

    let a = id_of(&state, first, "a");
    let event = UiEvent::MoveQueued {
        agent_id: first.to_hex(),
        id: a,
        to: 100,
    };
    handle_ui_event(&mut state, event, &links).await;
    assert_eq!(queue_texts(&state, first), ["c", "b", "a"]);
    fixture.gate.add_permits(4);
}

#[tokio::test]
async fn edit_queued_changes_a_message_and_leaves_commands_alone() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["typo"]).await;
    let command = UiEvent::RunCommand {
        agent_id: first.to_hex(),
        command: "true".to_string(),
        cols: 80,
    };
    handle_ui_event(&mut state, command, &links).await;

    let id = id_of(&state, first, "typo");
    let edit = UiEvent::EditQueued {
        agent_id: first.to_hex(),
        id,
        text: "fixed".to_string(),
        attachments: Vec::new(),
    };
    handle_ui_event(&mut state, edit, &links).await;
    let id = id_of(&state, first, "! true");
    let edit = UiEvent::EditQueued {
        agent_id: first.to_hex(),
        id,
        text: "rm -rf /".to_string(),
        attachments: Vec::new(),
    };
    handle_ui_event(&mut state, edit, &links).await;
    assert_eq!(queue_texts(&state, first), ["fixed", "! true"]);
    fixture.gate.add_permits(2);
}

#[tokio::test]
async fn send_queued_item_now_puts_that_message_into_the_running_turn() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["older", "urgent"]).await;
    let id = id_of(&state, first, "urgent");
    drain(&mut commands);
    let event = UiEvent::SendQueuedItemNow {
        agent_id: first.to_hex(),
        id,
    };
    handle_ui_event(&mut state, event, &links).await;

    assert!(
        state.hub.is_running(first),
        "the turn goes on, not cancelled"
    );
    assert_eq!(queue_texts(&state, first), ["older"], "the old front waits");
    let shown = last_queue_shown(&mut commands, first).unwrap();
    let texts: Vec<&str> = shown.iter().map(|v| v.text.as_str()).collect();
    assert_eq!(texts, ["older"], "the chosen message left the panel");

    // The permit lets the slow turn's model call through; it reads the
    // message and ends, and "older" runs next.
    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    assert!(finished.unseen.is_empty(), "the turn took the message");
    handle_work_done(&mut state, finished).await;
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;

    let texts = user_texts(&state, first).join("\n");
    let urgent = texts.find("urgent").expect("the turn got the message");
    let older = texts.find("older").expect("the old front ran");
    assert!(urgent < older, "{texts}");
    assert!(state.queued.is_empty());
}

#[tokio::test]
async fn a_message_already_delivered_is_neither_removed_nor_edited_and_the_user_is_told() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);

    busy_with_queue(&mut state, &links, first, &["older", "sent"]).await;
    let id = id_of(&state, first, "sent");
    // It goes into the running turn: delivered, out of the queue.
    let now = UiEvent::SendQueuedItemNow {
        agent_id: first.to_hex(),
        id,
    };
    handle_ui_event(&mut state, now, &links).await;
    assert_eq!(queue_texts(&state, first), ["older"]);
    drain(&mut commands);

    let remove = UiEvent::RemoveQueued {
        agent_id: first.to_hex(),
        id,
    };
    handle_ui_event(&mut state, remove, &links).await;
    assert_eq!(
        warnings_for(&mut commands, first),
        [crate::event_loop::ui_events::queue::ALREADY_STARTED]
    );
    let edit = UiEvent::EditQueued {
        agent_id: first.to_hex(),
        id,
        text: "too late".to_string(),
        attachments: Vec::new(),
    };
    handle_ui_event(&mut state, edit, &links).await;
    assert_eq!(
        warnings_for(&mut commands, first),
        ["That message already started; your edit wasn't applied"]
    );
    assert_eq!(
        queue_texts(&state, first),
        ["older"],
        "the rest is untouched"
    );
    fixture.gate.add_permits(3);
}
