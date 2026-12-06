//! "Send to channel": a queued message, a sent one and a to-do the user
//! moves to another channel's coordinator.

use super::*;
use aura_exec_tools::todo::{TodoItem, TodoStatus};
use aura_store_db::{ChannelRecord, NewChannel};
use aura_ui::events::{ChannelCommand, ChannelMove, MoveItem};

async fn release_channel(fixture: &Fixture) -> ChannelRecord {
    channels::create_channel(
        &fixture.hub,
        NewChannel {
            slug: "release".to_string(),
            title: "Release".to_string(),
            description: "Ship the release.".to_string(),
            ..NewChannel::default()
        },
    )
    .await
    .unwrap()
}

fn send(agent: AgentId, channel: &ChannelRecord, item: MoveItem) -> UiEvent {
    UiEvent::SendToChannel(ChannelMove {
        agent_id: agent.to_hex(),
        channel_id: channel.id.clone(),
        item,
    })
}

/// A moved mark: the message's text, when it was sent, and the slug.
type Mark = (String, Option<u64>, String);

/// The warnings and the moved marks sent to `agent`'s chat.
fn told(commands: &mut mpsc::Receiver<UiCommand>, agent: AgentId) -> (Vec<String>, Vec<Mark>) {
    let hex = agent.to_hex();
    let mut warnings = Vec::new();
    let mut marks = Vec::new();
    for (to, command) in drain(commands) {
        if to.as_deref() != Some(hex.as_str()) {
            continue;
        }
        match command {
            UiCommand::ShowWarning(text) => warnings.push(text),
            UiCommand::Channel(ChannelCommand::Moved { text, at_ms, to }) => {
                marks.push((text, at_ms, to.slug));
            }
            _ => {}
        }
    }
    (warnings, marks)
}

fn item(id: &str, content: &str) -> TodoItem {
    TodoItem {
        id: id.to_string(),
        content: content.to_string(),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

#[tokio::test]
async fn a_queued_message_leaves_its_queue_for_the_channel_and_is_marked_moved() {
    let (fixture, mut commands) = fixture();
    let channel = release_channel(&fixture).await;
    let (first, coordinator) = (fixture.first, channel.coordinator);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "slow start", true), &links).await;
    handle_ui_event(&mut state, message(first, "tag the release", false), &links).await;
    let id = state.queued.views(first)[0].id;
    drain(&mut commands);

    handle_ui_event(
        &mut state,
        send(first, &channel, MoveItem::Queued { id }),
        &links,
    )
    .await;
    assert!(state.queued.views(first).is_empty(), "it left the queue");
    let (warnings, marks) = told(&mut commands, first);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        marks,
        [("tag the release".to_string(), None, "release".to_string())]
    );

    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, coordinator);
    handle_work_done(&mut state, finished).await;
    assert_eq!(user_texts(&state, coordinator), ["tag the release"]);

    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;
    assert_eq!(
        user_texts(&state, first),
        ["slow start"],
        "it never ran here"
    );
}

#[tokio::test]
async fn a_sent_message_moves_only_once_its_turn_is_stopped() {
    let (fixture, mut commands) = fixture();
    let channel = release_channel(&fixture).await;
    let (first, coordinator) = (fixture.first, channel.coordinator);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    let text = "slow: ship the release notes";
    handle_ui_event(&mut state, message(first, text, true), &links).await;
    drain(&mut commands);
    let sent = MoveItem::Sent {
        text: text.to_string(),
        at_ms: 1_000,
    };
    handle_ui_event(&mut state, send(first, &channel, sent.clone()), &links).await;
    let (warnings, marks) = told(&mut commands, first);
    assert_eq!(warnings, [channels::STOP_MESSAGE_FIRST]);
    assert!(marks.is_empty(), "nothing moved while it runs");
    assert!(!state.hub.is_running(coordinator));

    handle_ui_event(&mut state, UiEvent::Cancel(first.to_hex()), &links).await;
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, first);
    handle_work_done(&mut state, finished).await;
    drain(&mut commands);

    handle_ui_event(&mut state, send(first, &channel, sent), &links).await;
    let (warnings, marks) = told(&mut commands, first);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        marks,
        [(text.to_string(), Some(1_000), "release".to_string())]
    );
    assert!(state.hub.is_running(coordinator), "the channel took it");
    let told_first = user_texts(&state, first);
    assert!(
        told_first.iter().any(|note| note.contains("#release")),
        "{told_first:?}"
    );

    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, coordinator);
    handle_work_done(&mut state, finished).await;
    assert_eq!(user_texts(&state, coordinator), [text]);
}

#[tokio::test]
async fn a_todo_moves_to_the_channels_list_and_stays_here_cancelled_and_marked() {
    let (fixture, mut commands) = fixture();
    let channel = release_channel(&fixture).await;
    let (first, coordinator) = (fixture.first, channel.coordinator);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    state.idle.get_mut(&first).unwrap().todos = vec![item("1", "Parse"), item("2", "Tag it")];

    let todo = MoveItem::Todo {
        todo_id: "2".to_string(),
        text: "Tag it".to_string(),
    };
    handle_ui_event(&mut state, send(first, &channel, todo), &links).await;
    let (warnings, _) = told(&mut commands, first);
    assert!(warnings.is_empty(), "{warnings:?}");

    let mut moved = item("2", "Tag it (moved to #release)");
    moved.status = TodoStatus::Cancelled;
    assert_eq!(state.idle[&first].todos, [item("1", "Parse"), moved]);
    let theirs = &state.idle[&coordinator].todos;
    assert_eq!(theirs, &[item("1", "Tag it")]);
}

#[tokio::test]
async fn a_todo_of_a_working_agent_and_a_move_to_its_own_channel_are_refused() {
    let (fixture, mut commands) = fixture();
    let channel = release_channel(&fixture).await;
    let (first, coordinator) = (fixture.first, channel.coordinator);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "slow start", true), &links).await;
    drain(&mut commands);
    let todo = MoveItem::Todo {
        todo_id: "1".to_string(),
        text: "Parse".to_string(),
    };
    handle_ui_event(&mut state, send(first, &channel, todo.clone()), &links).await;
    let (warnings, _) = told(&mut commands, first);
    assert_eq!(warnings, [channels::STOP_TODO_FIRST]);
    assert!(!state.idle.contains_key(&coordinator), "nothing reached it");

    handle_ui_event(&mut state, send(coordinator, &channel, todo), &links).await;
    let (warnings, _) = told(&mut commands, coordinator);
    assert_eq!(warnings, ["This is #release already; nothing was moved"]);

    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;
}
