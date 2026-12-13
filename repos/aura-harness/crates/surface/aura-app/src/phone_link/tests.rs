use super::link::{apply, Link};
use super::projection::Projection;
use super::*;
use aura_ui::events::{
    ActivityData, AgentSummary, ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary,
    MessageData, MessageRole,
};
use aura_ui::provenance::PromptOrigin;
use aura_ui_relay::{Author, Command, MAX_MESSAGES};

const COORDINATOR: &str = "c0ffee";

fn for_coordinator(command: UiCommand) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: COORDINATOR.to_string(),
        command: Box::new(command),
    }
}

fn listed() -> UiCommand {
    UiCommand::SetChannels(vec![
        ChannelSummary {
            id: "ch1".to_string(),
            slug: "release".to_string(),
            title: "Release".to_string(),
            coordinator_id: COORDINATOR.to_string(),
            ..ChannelSummary::default()
        },
        ChannelSummary {
            id: "old".to_string(),
            archived: true,
            ..ChannelSummary::default()
        },
    ])
}

fn timed(mut row: MessageData, at: u64) -> MessageData {
    row.timestamp_ms = Some(at);
    row
}

fn projection(commands: &[UiCommand]) -> Projection {
    let mut projection = Projection::default();
    for command in commands {
        projection.apply(command);
    }
    projection
}

fn tool_row() -> MessageData {
    let mut tool = MessageData::new(MessageRole::Assistant, "");
    tool.activity = Some(ActivityData::Tool {
        id: "t".to_string(),
        name: "run_command".to_string(),
        args: "{\"secret\":1}".to_string(),
        result: None,
        is_error: false,
        duration_ms: None,
        policy: None,
    });
    tool
}

fn agent_post(at_ms: u64) -> ChannelPostView {
    ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "a".to_string(),
            code: Some("RUS1".to_string()),
            name: String::new(),
        },
        text: "merged".to_string(),
        at_ms,
        ..ChannelPostView::default()
    }
}

#[test]
fn a_channel_carries_its_coordinators_chat_and_posts_by_time() {
    let rows = vec![
        timed(MessageData::prompt("ship it", PromptOrigin::User), 10),
        timed(MessageData::new(MessageRole::System, "token abc"), 11),
        timed(tool_row(), 12),
        timed(MessageData::new(MessageRole::Assistant, "done"), 30),
    ];
    let projection = projection(&[
        listed(),
        for_coordinator(UiCommand::LoadConversation(rows)),
        UiCommand::Channel(ChannelCommand::Post {
            channel_id: "ch1".to_string(),
            post: agent_post(20),
        }),
        for_coordinator(UiCommand::StartStreaming),
        for_coordinator(UiCommand::AppendText("Work".to_string())),
        for_coordinator(UiCommand::AppendText("ing".to_string())),
    ]);
    let state = projection.state("desk", 5);
    assert_eq!(state.channels.len(), 1, "archived channels are left out");
    let channel = &state.channels[0];
    let seen: Vec<(&Author, &str)> = channel
        .messages
        .iter()
        .map(|m| (&m.author, m.text.as_str()))
        .collect();
    let tool = Author::Tool {
        name: "run_command".to_string(),
    };
    let agent = Author::Agent {
        name: "RUS1".to_string(),
    };
    assert_eq!(
        seen,
        vec![
            (&Author::User, "ship it"),
            (&tool, "run_command"),
            (&agent, "merged"),
            (&Author::Coordinator, "done"),
        ],
        "system rows and tool arguments stay on this device"
    );
    assert_eq!(channel.streaming, "Working");
}

#[test]
fn a_finished_reply_becomes_an_entry_and_the_timeline_is_bounded() {
    let mut commands = vec![listed()];
    for n in 0..(MAX_MESSAGES + 5) {
        let row = MessageData::prompt(format!("m{n}"), PromptOrigin::User);
        commands.push(for_coordinator(UiCommand::ShowMessage(row)));
    }
    commands.push(for_coordinator(UiCommand::AppendText("reply".to_string())));
    commands.push(for_coordinator(UiCommand::FinishStreaming));
    let state = projection(&commands).state("desk", 5);
    let messages = &state.channels[0].messages;
    assert_eq!(messages.len(), MAX_MESSAGES);
    assert_eq!(messages.last().map(|m| m.text.as_str()), Some("reply"));
    assert!(state.channels[0].streaming.is_empty());
}

#[test]
fn approvals_wait_until_answered_anywhere_or_the_turn_ends() {
    let ask = |id: &str| {
        for_coordinator(UiCommand::RequestApproval {
            id: id.to_string(),
            tool: "run_command".to_string(),
            description: "cargo test".to_string(),
            always: String::new(),
        })
    };
    let mut projection = projection(&[listed(), ask("r1"), ask("r2"), ask("r3")]);
    projection.apply(&for_coordinator(UiCommand::CloseApproval("r1".to_string())));
    projection.observe(&UiEvent::Deny("r2".to_string()));
    let waiting = &projection.state("desk", 0).channels[0].approvals;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, "r3");
    projection.apply(&for_coordinator(UiCommand::Complete));
    assert!(projection.state("desk", 0).channels[0].approvals.is_empty());
}

#[test]
fn a_phone_command_comes_to_the_event_the_ui_would_send() {
    let ask = for_coordinator(UiCommand::RequestApproval {
        id: "r1".to_string(),
        tool: "t".to_string(),
        description: "d".to_string(),
        always: String::new(),
    });
    let mut projection = projection(&[listed(), ask]);
    let send = Command::Send {
        channel: "ch1".to_string(),
        text: "hi".to_string(),
    };
    let applied = projection.command(send).unwrap();
    assert!(matches!(
        applied.event,
        UiEvent::UserMessage { ref agent_id, ref text, shown: false, .. }
            if agent_id == COORDINATOR && text == "hi"
    ));
    assert!(applied.close.is_none());
    let deny = Command::Deny {
        request: "r1".to_string(),
    };
    let applied = projection.command(deny).unwrap();
    assert!(matches!(applied.event, UiEvent::Deny(ref id) if id == "r1"));
    assert!(matches!(
        applied.close,
        Some(UiCommand::ForAgent { ref agent_id, .. }) if agent_id == COORDINATOR
    ));
    assert!(projection.state("desk", 0).channels[0].approvals.is_empty());
    let unknown = Command::Stop {
        channel: "nope".to_string(),
    };
    assert!(projection.command(unknown).is_none());
}

#[test]
fn unaddressed_chat_commands_are_the_active_agents_and_others_are_dropped() {
    let mut projection = projection(&[
        listed(),
        UiCommand::SetActiveAgent(COORDINATOR.to_string()),
        UiCommand::ShowMessage(MessageData::prompt("hi", PromptOrigin::User)),
    ]);
    let before = projection.version();
    projection.apply(&UiCommand::ForAgent {
        agent_id: "not-a-coordinator".to_string(),
        command: Box::new(UiCommand::AppendText("x".to_string())),
    });
    projection.apply(&UiCommand::SetStatus("busy".to_string()));
    assert_eq!(
        projection.version(),
        before,
        "nothing the phone sees changed"
    );
    projection.apply(&UiCommand::SetAgents(vec![AgentSummary {
        id: COORDINATOR.to_string(),
        running: true,
        ..AgentSummary::default()
    }]));
    let channel = &projection.state("desk", 0).channels[0];
    assert!(channel.busy);
    assert_eq!(channel.messages.len(), 1);
}

/// A link over fresh channels: the session's events and the UI's
/// commands, with their receivers.
fn link(
    projection: Projection,
) -> (
    Link,
    mpsc::Sender<UiEvent>,
    mpsc::Receiver<UiEvent>,
    mpsc::Sender<UiCommand>,
    mpsc::Receiver<UiCommand>,
) {
    let (events, session) = mpsc::channel(8);
    let (to_ui, ui) = mpsc::channel(8);
    let link = Link {
        projection: Arc::new(Mutex::new(projection)),
        events: events.downgrade(),
        to_ui: to_ui.downgrade(),
        data_dir: std::env::temp_dir(),
    };
    (link, events, session, to_ui, ui)
}

#[tokio::test]
async fn a_phone_message_reaches_the_coordinator_as_if_typed_here() {
    let (link, _events, mut session, _to_ui, _ui) = link(projection(&[listed()]));
    let send = Command::Send {
        channel: "ch1".to_string(),
        text: "from the phone".to_string(),
    };
    apply(&link, send).await;
    match session.try_recv().unwrap() {
        UiEvent::UserMessage {
            agent_id,
            text,
            shown,
            attachments,
        } => {
            assert_eq!(
                (agent_id.as_str(), text.as_str()),
                (COORDINATOR, "from the phone")
            );
            assert!(!shown && attachments.is_empty(), "the session shows it");
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_approval_answered_on_the_phone_closes_on_the_desktop_too() {
    let ask = for_coordinator(UiCommand::RequestApproval {
        id: "r1".to_string(),
        tool: "t".to_string(),
        description: "d".to_string(),
        always: String::new(),
    });
    let (link, _events, mut session, _to_ui, mut ui) = link(projection(&[listed(), ask]));
    apply(
        &link,
        Command::Approve {
            request: "r1".to_string(),
        },
    )
    .await;
    assert!(matches!(session.try_recv().unwrap(), UiEvent::Approve(id) if id == "r1"));
    match ui.try_recv().unwrap() {
        UiCommand::ForAgent { agent_id, command } => {
            assert_eq!(agent_id, COORDINATOR);
            assert!(matches!(*command, UiCommand::CloseApproval(id) if id == "r1"));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn stop_cancels_the_coordinator_and_an_unknown_channel_sends_nothing() {
    let (link, _events, mut session, _to_ui, _ui) = link(projection(&[listed()]));

    let unknown = Command::Stop {
        channel: "gone".to_string(),
    };
    apply(&link, unknown).await;
    apply(
        &link,
        Command::Stop {
            channel: "ch1".to_string(),
        },
    )
    .await;
    assert!(matches!(session.try_recv().unwrap(), UiEvent::Cancel(id) if id == COORDINATOR));
    assert!(
        session.try_recv().is_err(),
        "an unknown channel sends nothing"
    );
}

#[tokio::test]
async fn the_tees_pass_everything_in_order_and_end_with_the_ui() {
    let shared = Shared::default();
    let (session_tx, session_rx) = mpsc::channel(8);
    let (to_ui, mut ui) = mpsc::channel(8);
    let commands = tokio::spawn(tee_commands(session_rx, to_ui, Arc::clone(&shared)));
    session_tx.send(listed()).await.unwrap();
    session_tx.send(UiCommand::Complete).await.unwrap();
    assert!(matches!(ui.recv().await, Some(UiCommand::SetChannels(_))));
    assert!(matches!(ui.recv().await, Some(UiCommand::Complete)));
    assert_eq!(lock(&shared).state("d", 0).channels.len(), 1);
    drop(ui);
    session_tx.send(UiCommand::Complete).await.unwrap();
    commands.await.unwrap();

    let (ui_tx, ui_rx) = mpsc::channel(8);
    let (to_session, mut session) = mpsc::channel(8);
    let dir = tempfile::tempdir().unwrap();
    let (to_ui, _ui) = mpsc::channel(8);
    let (switch, _switched) = Switch::new(dir.path(), None, to_ui.downgrade());
    let events = tokio::spawn(tee_events(ui_rx, to_session, shared, switch));
    ui_tx.send(UiEvent::Approve("x".to_string())).await.unwrap();
    assert!(matches!(session.recv().await, Some(UiEvent::Approve(_))));
    drop(ui_tx);
    events.await.unwrap();
    assert!(
        session.recv().await.is_none(),
        "the session sees the UI close"
    );
}

#[test]
fn the_switch_reads_the_usual_words_for_on() {
    for on in ["1", "true", "ON", " yes "] {
        assert!(is_on(on), "{on}");
    }
    for off in ["", "0", "off", "no", "maybe"] {
        assert!(!is_on(off), "{off}");
    }
}
