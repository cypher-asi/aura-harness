//! A message the user sends into a busy agent's turn cuts short the
//! command the turn runs, so the next step reads it; notices and other
//! agents' follow-ups wait for the step ([`delivery::steer`]).

use super::*;
use crate::event_loop::delivery::deliver_notice;
use crate::event_loop::steering::SteerSource;

/// Wait until a foreground command of `agent` runs.
async fn command_runs(agent: AgentId) {
    let hex = agent.to_hex();
    for _ in 0..500 {
        if aura_exec_tools::has_running_command(&hex) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the command never started");
}

/// Approve the first call `agent` asks about.
async fn approve(
    state: &mut LoopState<'_>,
    links: &LinkSender,
    commands: &mut mpsc::Receiver<UiCommand>,
    agent: AgentId,
) {
    let hex = agent.to_hex();
    let asked = async {
        loop {
            let command = commands.recv().await.expect("command channel closed");
            if let UiCommand::ForAgent { agent_id, command } = command {
                if let (true, UiCommand::RequestApproval { id, .. }) = (agent_id == hex, *command) {
                    return id;
                }
            }
        }
    };
    let id = tokio::time::timeout(Duration::from_secs(10), asked)
        .await
        .expect("no approval was asked for");
    handle_ui_event(state, UiEvent::Approve(id), links).await;
}

/// Queue `text` for `agent`, then send it now, as Enter on the empty
/// prompt does.
async fn send_now(state: &mut LoopState<'_>, links: &LinkSender, agent: AgentId, text: &str) {
    handle_ui_event(state, message(agent, text, false), links).await;
    handle_ui_event(state, UiEvent::SendQueuedNow(agent.to_hex()), links).await;
}

type LinkSender = mpsc::Sender<auth::LinkOutcome>;

#[tokio::test]
async fn a_message_sent_now_cuts_a_silent_command_and_is_read_next_step() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "wait silently", true), &links).await;
    approve(&mut state, &links, &mut commands, first).await;
    command_runs(first).await;
    send_now(&mut state, &links, first, "stop and commit").await;

    // `next_done` gives up after 10 seconds, well before the 30-second
    // sleep would end on its own.
    let finished = next_done(&mut done).await;
    assert!(finished.unseen.is_empty(), "the turn took the message");
    handle_work_done(&mut state, finished).await;

    let conversation = serde_json::to_string(&state.idle[&first].messages).unwrap();
    let cut = conversation
        .find("[INTERRUPTED]")
        .expect("the command's result says a message cut it short");
    let read = conversation
        .find("stop and commit")
        .expect("the turn read the message");
    assert!(cut < read, "{conversation}");
    assert!(!aura_exec_tools::has_running_command(&first.to_hex()));
}

#[tokio::test]
async fn a_notice_into_the_turn_leaves_the_running_command_alone() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let hex = first.to_hex();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "slow start", true), &links).await;
    let command = aura_exec_tools::register_tool_command(&hex);
    assert!(deliver_notice(&mut state, first, "main moved", None, false).await);
    assert!(!aura_exec_tools::command_was_stopped(&hex));
    assert!(
        !aura_exec_tools::command_was_interrupted(&hex),
        "a notice waits for the step"
    );

    send_now(&mut state, &links, first, "urgent").await;
    assert!(
        aura_exec_tools::command_was_interrupted(&hex),
        "the user's message cuts it short"
    );
    drop(command);

    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    assert!(finished.unseen.is_empty());
    handle_work_done(&mut state, finished).await;
    let texts = user_texts(&state, first).join("\n");
    let steered = format!("{}urgent", SteerSource::User.prefix());
    assert!(texts.contains(&steered), "{texts}");
}
