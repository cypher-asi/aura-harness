//! Follow-ups for a busy member: injected into its running turn at the
//! next step, stopping that turn to run first, or (see
//! `inbox_mid_turn.rs`) queued ([`crate::event_loop::inbox`]'s
//! `follow_up`).

use super::inbox::{assign_footer_asking, channel_with_member, code, SLOW_FOOTER};
use super::inbox_mid_turn::texts_of;
use super::*;
use crate::event_loop::inbox::{assign, AssignArgs, HubLink, PeerHooks};
use crate::event_loop::notices::Notice;
use aura_exec_tools::todo::task_report_line;
use aura_exec_tools::{AgentControlHook, AgentMessage, DeliveryMode};
use aura_ui::events::{MailDelivery, SteeredMail};

const KEEP_TABS: &str = "Keep the text tabs, only remove the repeated headers.";

/// `KEEP_TABS` from `from` to `to`, about `subject`, delivered as
/// `delivery`, sent as its `send_to_agent` sends it.
async fn write(
    fixture: &Fixture,
    from: AgentId,
    to: &str,
    subject: Option<&str>,
    delivery: Option<DeliveryMode>,
) {
    let link = HubLink::default();
    link.set(&fixture.hub);
    let message = AgentMessage {
        delivery,
        ..AgentMessage::new(to, KEEP_TABS)
    };
    PeerHooks::new(link, from, None)
        .deliver_message_in_thread(message, subject)
        .await
        .unwrap();
}

/// Start the fixture's second agent, a member of `#site`, on the slow
/// footer as todo 3. Returns the coordinator and the member's code.
async fn busy_on_the_footer(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    notices: &mut mpsc::UnboundedReceiver<Notice>,
) -> (AgentId, String) {
    let coordinator = channel_with_member(fixture).await;
    let worker = code(fixture, fixture.second);
    assign_footer_asking(fixture, coordinator, &worker, SLOW_FOOTER).await;
    notices::handle_notice(state, notices.try_recv().unwrap()).await;
    assert!(
        state.hub.is_running(fixture.second),
        "the footer is under way"
    );
    (coordinator, worker)
}

/// The system lines `agent`'s chat got that mention `about`.
fn chat_lines(
    commands: &mut mpsc::Receiver<UiCommand>,
    agent: AgentId,
    about: &str,
) -> Vec<String> {
    let hex = agent.to_hex();
    drain(commands)
        .into_iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .filter_map(|(_, command)| match command {
            UiCommand::ShowMessage(message) => Some(message.content),
            UiCommand::MailSteered(mail) => Some(mail_line(&mail)),
            _ => None,
        })
        .filter(|line| line.contains(about))
        .collect()
}

/// `mail` as its chat's folded line reads: `✉ <its first line> · <how it
/// went>`.
fn mail_line(mail: &SteeredMail) -> String {
    let first = mail.prompt.lines().next().unwrap_or_default();
    format!("✉ {first} · {}", mail.delivery.outcome())
}

/// The follow-ups `agent`'s chat got, whole, with how they went.
fn steered_mail(commands: &mut mpsc::Receiver<UiCommand>, agent: AgentId) -> Vec<SteeredMail> {
    let hex = agent.to_hex();
    drain(commands)
        .into_iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .filter_map(|(_, command)| match command {
            UiCommand::MailSteered(mail) => Some(mail),
            _ => None,
        })
        .collect()
}

/// The notices for `to` waiting in `notices`.
fn notices_for(notices: &mut mpsc::UnboundedReceiver<Notice>, to: AgentId) -> Vec<Notice> {
    std::iter::from_fn(|| notices.try_recv().ok())
        .filter(|notice| notice.to == to)
        .collect()
}

/// That `reports` is the one report on todo 3, finished.
fn one_footer_report(reports: &[Notice]) {
    let [report] = reports else {
        panic!("one report: {reports:?}");
    };
    let done = task_report_line("3", true, Some(&[]));
    assert!(report.prompt.ends_with(&done), "{}", report.prompt);
}

#[tokio::test]
async fn a_follow_up_on_the_task_under_way_goes_into_its_turn_by_default() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let (coordinator, worker) = busy_on_the_footer(&fixture, &mut state, &mut notices).await;

    // No subject: it carries on "Footer", the work under way.
    write(&fixture, coordinator, &worker, None, None).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert!(state.hub.is_running(member), "its turn runs on");
    assert_eq!(state.queued.len(member), 0, "nothing waits");
    let lines = chat_lines(&mut commands, member, "added to the running turn");
    assert!(lines.iter().any(|line| line.starts_with("✉ ")), "{lines:?}");

    fixture.gate.add_permits(2);
    let finished = next_done(&mut done).await;
    assert_eq!(finished.failure, None);
    assert!(finished.unseen.is_empty(), "the turn took it");
    let texts = texts_of(&finished);
    assert!(
        texts.iter().any(|text| text.contains(KEEP_TABS)),
        "{texts:?}"
    );
    handle_work_done(&mut state, finished).await;

    assert_eq!(state.hub.inbox.owed_by(member), 0, "both are answered");
    one_footer_report(&notices_for(&mut notices, coordinator));
    assert!(!state.hub.is_running(member), "nothing runs after");
}

#[tokio::test]
async fn an_injected_message_on_a_new_subject_goes_into_the_turn_too() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let (coordinator, worker) = busy_on_the_footer(&fixture, &mut state, &mut notices).await;

    let inject = Some(DeliveryMode::Inject);
    write(&fixture, coordinator, &worker, Some("Headers"), inject).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert_eq!(state.queued.len(member), 0);
    // The chat gets the whole message, to open from its headline.
    let mail = steered_mail(&mut commands, member);
    let [mail] = mail.as_slice() else {
        panic!("one follow-up: {mail:?}");
    };
    assert_eq!(mail.delivery, MailDelivery::Injected);
    assert!(mail.prompt.contains(KEEP_TABS), "{}", mail.prompt);
    assert!(mail.prompt.contains(": Headers\n"), "{}", mail.prompt);

    fixture.gate.add_permits(2);
    let finished = next_done(&mut done).await;
    assert!(texts_of(&finished)
        .iter()
        .any(|text| text.contains(KEEP_TABS)));
    handle_work_done(&mut state, finished).await;
    one_footer_report(&notices_for(&mut notices, coordinator));
}

#[tokio::test]
async fn work_assigned_to_a_member_on_the_same_task_goes_into_its_turn() {
    let (fixture, _commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let (coordinator, worker) = busy_on_the_footer(&fixture, &mut state, &mut notices).await;

    let args = AssignArgs {
        to: Some(worker),
        subject: "Footer".to_string(),
        prompt: KEEP_TABS.to_string(),
        ..AssignArgs::default()
    };
    let said = assign(&state.hub, coordinator, args).await.unwrap();
    assert!(said.contains("added to its running turn"), "{said}");
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert_eq!(state.queued.len(member), 0);

    fixture.gate.add_permits(2);
    let finished = next_done(&mut done).await;
    assert!(texts_of(&finished)
        .iter()
        .any(|text| text.contains(KEEP_TABS)));
    handle_work_done(&mut state, finished).await;
    assert_eq!(state.hub.inbox.owed_by(member), 0);
    one_footer_report(&notices_for(&mut notices, coordinator));
}

#[tokio::test]
async fn fresh_work_is_never_sent_into_a_running_turn() {
    let (fixture, _commands) = fixture();
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let (coordinator, worker) = busy_on_the_footer(&fixture, &mut state, &mut notices).await;

    let args = AssignArgs {
        to: Some(worker),
        subject: "Footer".to_string(),
        prompt: KEEP_TABS.to_string(),
        fresh: Some(true),
        delivery: Some(DeliveryMode::Inject),
        ..AssignArgs::default()
    };
    let refused = assign(&state.hub, coordinator, args).await.unwrap_err();
    assert!(refused.contains("`fresh`"), "{refused}");
    assert!(notices.try_recv().is_err(), "nothing was sent");
}

#[tokio::test]
async fn an_interrupting_follow_up_stops_the_turn_and_runs_first() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let (coordinator, worker) = busy_on_the_footer(&fixture, &mut state, &mut notices).await;

    let interrupt = Some(DeliveryMode::Interrupt);
    write(&fixture, coordinator, &worker, None, interrupt).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    let lines = chat_lines(&mut commands, member, "stopped the running turn");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(state.queued.len(member), 1, "it runs next");

    let stopped = next_done(&mut done).await;
    fixture.gate.add_permits(2);
    handle_work_done(&mut state, stopped).await;
    assert_eq!(
        state.hub.inbox.owed_by(member),
        2,
        "the stop gave up nothing"
    );
    assert!(
        notices_for(&mut notices, coordinator).is_empty(),
        "no report yet"
    );

    let next = next_done(&mut done).await;
    handle_work_done(&mut state, next).await;
    let asked = user_texts(&state, member);
    let last = asked.last().cloned().unwrap_or_default();
    assert!(last.contains("Your last turn was stopped"), "{asked:?}");
    assert!(last.contains(KEEP_TABS), "{asked:?}");
    assert_eq!(state.hub.inbox.owed_by(member), 0);
    one_footer_report(&notices_for(&mut notices, coordinator));
}

#[tokio::test]
async fn an_idle_member_starts_on_a_message_at_once_whatever_the_mode() {
    for mode in [DeliveryMode::Interrupt, DeliveryMode::Inject] {
        idle_member_starts_at_once(mode).await;
    }
}

/// A message `mode` would send into a running turn, to an idle member,
/// starts its turn at once.
async fn idle_member_starts_at_once(mode: DeliveryMode) {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let worker = code(&fixture, member);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    write(&fixture, coordinator, &worker, None, Some(mode)).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert!(state.hub.is_running(member), "{mode:?} starts it");
    assert_eq!(state.queued.len(member), 0);
    finish_turn(&mut state, &mut done, member).await;
    let lines = chat_lines(&mut commands, member, "running turn");
    assert!(lines.is_empty(), "no turn was running: {lines:?}");
}

#[tokio::test]
async fn an_interrupt_stops_a_cloud_turn_and_its_reports_wait_for_the_next() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let worker = code(&fixture, member);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    cloud::follow::mark_running(&state, member, true);
    subagents::lock(&state.hub.cloud_turns).insert(member);

    let interrupt = Some(DeliveryMode::Interrupt);
    write(&fixture, coordinator, &worker, None, interrupt).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert_eq!(state.queued.len(member), 1, "it waits for the stop");

    // The machine ends the turn it was told to stop.
    let outcome = cloud::TurnOutcome {
        failure: Some("it was stopped".to_string()),
        messages: None,
        said: None,
    };
    cloud::handle_ended(&mut state, cloud::Ended::Turn(member, Some(outcome))).await;
    assert_eq!(state.hub.inbox.owed_by(member), 1, "nothing was given up");
    assert!(notices_for(&mut notices, coordinator).is_empty());

    finish_turn(&mut state, &mut done, member).await;
    let asked = user_texts(&state, member);
    let last = asked.last().cloned().unwrap_or_default();
    assert!(last.contains("Your last turn was stopped"), "{asked:?}");
    assert_eq!(
        state.hub.inbox.owed_by(member),
        0,
        "the next turn answered it"
    );
    assert_eq!(notices_for(&mut notices, coordinator).len(), 1);
}

#[tokio::test]
async fn a_cloud_turn_that_takes_no_input_gets_the_follow_up_next() {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let worker = code(&fixture, member);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    cloud::follow::mark_running(&state, member, true);

    let inject = Some(DeliveryMode::Inject);
    write(&fixture, coordinator, &worker, None, inject).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    let lines = chat_lines(&mut commands, member, "couldn't take it now");
    assert_eq!(lines.len(), 1, "{lines:?}");
    // It went the way of any message: the fixture's member has no machine,
    // so that starts it here, where a cloud member's waits in its queue.
    assert!(state.hub.is_running(member) || state.queued.len(member) == 1);
}

/// Wait for `agent`'s turn to end and hand it to the loop.
async fn finish_turn(
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    agent: AgentId,
) {
    let finished = next_done(done).await;
    assert_eq!(finished.agent_id, agent);
    handle_work_done(state, finished).await;
}
