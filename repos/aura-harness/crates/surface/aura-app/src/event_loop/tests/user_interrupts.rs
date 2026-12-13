//! A message the user sends into a busy agent's turn cuts short the
//! command the turn runs and the model call under way, so the model
//! reads it at once; notices and other agents' follow-ups wait for the
//! step ([`delivery::steer`]).

use super::*;
use crate::event_loop::delivery::deliver_notice;
use crate::event_loop::steering::SteerSource;
use std::time::Instant;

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

/// How long `agent`'s model took to be told `text` after `since`, at most
/// five seconds.
async fn told_within(fixture: &Fixture, agent: AgentId, text: &str, since: Instant) -> Duration {
    loop {
        if fixture
            .sent_by(agent)
            .iter()
            .any(|sent| sent.said.contains(text))
        {
            return since.elapsed();
        }
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "never told {text:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A message the user force-sends while the model is thinking reaches the
/// model within a second: the call under way stops for it instead of the
/// message waiting for that call, and its tools, to end.
#[tokio::test]
async fn a_force_sent_message_reaches_a_thinking_model_within_a_second() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    // The model holds "slow" calls until the test lets them through, as a
    // long think does.
    handle_ui_event(&mut state, message(first, "slow start", true), &links).await;
    told_within(&fixture, first, "slow start", Instant::now()).await;
    let sent = Instant::now();
    send_now(&mut state, &links, first, "stop and commit").await;
    let took = told_within(&fixture, first, "stop and commit", sent).await;
    assert!(took < Duration::from_secs(1), "took {took:?}");

    // The next call still says "slow": it opens with the first prompt.
    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    assert!(finished.unseen.is_empty(), "the turn took the message");
    handle_work_done(&mut state, finished).await;
    let answered = state.idle[&first]
        .messages
        .iter()
        .filter(|m| m.role == aura_model::Role::Assistant)
        .count();
    assert_eq!(
        answered, 1,
        "one answer, to both; the stopped call left nothing"
    );
}

#[tokio::test]
async fn a_question_during_a_command_gets_a_receipt_then_one_answer() {
    use super::inbox::channel_with_member;

    let (fixture, _commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    state.hub.set_permissions(
        member,
        Permissions::new(aura_ui::PermissionMode::Agent, aura_ui::ApprovalLevel::Yolo),
    );
    handle_ui_event(
        &mut state,
        message(member, "block for inbox test", true),
        &links,
    )
    .await;

    command_runs(member).await;
    let coordinator = channel_with_member(&fixture).await;
    let start = Instant::now();
    let receipt = ask(&fixture, coordinator, member).await;
    eprintln!("receipt {:?}: {receipt}", start.elapsed());
    let id = receipt.split_whitespace().nth(1).unwrap();
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert!(aura_exec_tools::has_running_command(&member.to_hex()));
    let reply = tokio::time::timeout(Duration::from_secs(8), notices.recv())
        .await
        .unwrap()
        .unwrap();
    eprintln!("reply {:?}: {}", start.elapsed(), reply.prompt);
    assert_eq!(reply.to, coordinator);
    assert!(reply.prompt.contains(id) && reply.prompt.contains("SSH check passed"));

    assert!(done.try_recv().is_err());
    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    let conversation = serde_json::to_string(&finished.session.as_ref().unwrap().messages).unwrap();
    assert!(conversation.contains("Answer to "), "{conversation}");
    assert!(conversation.contains("safe-step") && !conversation.contains("[INTERRUPTED]"));
    handle_work_done(&mut state, finished).await;
    assert!(notices.try_recv().is_err());
}

async fn ask(fixture: &Fixture, coordinator: AgentId, member: AgentId) -> String {
    use crate::event_loop::inbox::{HubLink, PeerHooks};
    use aura_exec_tools::{AgentControlHook, AgentMessage};
    let link = HubLink::default();
    link.set(&fixture.hub);
    let hooks = PeerHooks::new(link, coordinator, None);

    let worker = super::inbox::code(fixture, member);
    let receipt = hooks
        .deliver_with_receipt(
            AgentMessage::new(&worker, "SSH check result?"),
            Some("Connection"),
        )
        .await
        .unwrap()
        .unwrap();

    assert!(receipt.contains("blocked"));
    receipt
}

pub(super) fn question_tool(last: &str) -> Option<MockResponse> {
    if last.contains("block for inbox test") {
        return Some(MockResponse::tool_use(
            "toolu_wait",
            "run_command",
            serde_json::json!({"program":"sh","args":["-c","sleep 2; echo safe-step"]}),
        ));
    }
    if !last.contains("SSH check result?") {
        return None;
    }
    let (_, reply) = last.split_once("Use send_to_agent agent_id=")?;
    let (target, subject) = reply.split_once(" subject=")?;
    Some(MockResponse::tool_use(
        "toolu_reply",
        "send_to_agent",
        serde_json::json!({"agent_id":target,"subject":subject.split_whitespace().next()?,"content":"SSH check passed"}),
    ))
}
