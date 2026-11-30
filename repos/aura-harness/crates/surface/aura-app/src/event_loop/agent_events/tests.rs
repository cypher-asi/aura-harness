//! What a turn's events show in its agent's chat.

use super::*;
use crate::event_loop::tasks::TaskBoard;
use std::sync::Arc;

/// The commands `events` send to the chat of the agent whose turn it is.
async fn chat_commands(events: Vec<AgentLoopEvent>) -> Vec<UiCommand> {
    forward(events).await.0
}

/// The chat commands `events` send, and what the forwarder kept of them.
async fn forward(events: Vec<AgentLoopEvent>) -> (Vec<UiCommand>, ForwarderState) {
    let agent = AgentId::new([1; 32]);
    let (commands, mut shown) = mpsc::channel(64);
    let (events_tx, events_rx) = mpsc::channel(64);
    for event in events {
        events_tx.send(event).await.unwrap();
    }
    drop(events_tx);
    let plan = TurnPlan {
        agent,
        tasks: Arc::new(TaskBoard::default()),
        workspace: PathBuf::new(),
        building: None,
        build: Build::WhenAsked,
        hub: crate::event_loop::HubLink::default(),
    };
    let ui = AgentUi::new(commands, agent);
    let state = forward_agent_events(events_rx, ui, None, None, plan, None).await;
    let mut out = Vec::new();
    while let Ok(command) = shown.try_recv() {
        if let UiCommand::ForAgent { command, .. } = command {
            out.push(*command);
        }
    }
    (out, state)
}

fn model_call(iteration: usize) -> AgentLoopEvent {
    AgentLoopEvent::IterationComplete {
        iteration,
        input_tokens: 100,
        output_tokens: 10,
    }
}

#[tokio::test]
async fn each_model_call_writes_a_reply_of_its_own() {
    let commands = chat_commands(vec![
        AgentLoopEvent::TextDelta("FEN6 built it.".into()),
        model_call(0),
        AgentLoopEvent::TextDelta("Nothing is blocked.".into()),
        model_call(1),
    ])
    .await;

    let replies: Vec<&str> = commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::StartStreaming => Some("start"),
            UiCommand::AppendText(text) => Some(text.as_str()),
            UiCommand::FinishStreaming => Some("finish"),
            _ => None,
        })
        .collect();
    assert_eq!(
        replies,
        [
            "start",
            "FEN6 built it.",
            "finish",
            "start",
            "Nothing is blocked.",
            "finish"
        ],
        "the second call's text must not run on from the first's"
    );
}

#[tokio::test]
async fn a_spent_limit_shows_as_an_error_saying_what_to_do() {
    let limit = "Claude plan limit reached (weekly window); it resets in 3d 4h.";
    let (commands, state) = forward(vec![
        AgentLoopEvent::Error {
            code: "stream_error".into(),
            message: "overloaded_error: Overloaded".into(),
            recoverable: true,
        },
        AgentLoopEvent::Error {
            code: ERROR_LIMIT_REACHED.into(),
            message: limit.into(),
            recoverable: false,
        },
    ])
    .await;
    let notes: Vec<&UiCommand> = commands
        .iter()
        .filter(|c| matches!(c, UiCommand::ShowError(_) | UiCommand::ShowWarning(_)))
        .collect();
    assert!(
        matches!(
            notes.as_slice(),
            [UiCommand::ShowWarning(soft), UiCommand::ShowError(shown)]
                if soft == "overloaded_error: Overloaded"
                    && shown.starts_with(limit)
                    && shown.contains("/model")
        ),
        "{notes:?}"
    );
    assert_eq!(state.error_shown.as_deref(), Some(limit));
}

#[test]
fn a_factory_plan_is_built_next_and_asks_for_no_implement() {
    let factory = super::sink::plan_ready_note("Fix it", ".aura/plans/a.plan.md", Build::RightAway);
    assert!(factory.contains("built next"), "{factory}");
    assert!(
        !factory.contains("implement") && !factory.contains("/build"),
        "{factory}"
    );
    let by_hand = super::sink::plan_ready_note("Fix it", ".aura/plans/a.plan.md", Build::WhenAsked);
    assert!(by_hand.contains("say \"implement\""), "{by_hand}");
}
