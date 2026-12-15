//! Coordinators stay on ([`crate::event_loop::inbox::always_on`]): the
//! user's Stop ends what a coordinator runs, never its taking of its
//! members' reports, here or on a machine, and not across a restart.
//! Members keep the lasting stop, the setting turns it all off, and the
//! user's `/archive` still puts a coordinator away.

use super::inbox::{assign_footer, channel_with_member, code};
use super::inbox_restart::restart;
use super::*;

/// What a turn stopped on its machine copies back.
fn stopped_outcome() -> cloud::TurnOutcome {
    cloud::TurnOutcome {
        failure: Some("it was stopped".to_string()),
        messages: None,
        said: None,
    }
}

/// The member's report to `coordinator` on its footer assignment, run to
/// its end: the notice is still to be handed to the loop.
async fn members_report(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<notices::Notice>,
    coordinator: AgentId,
) -> notices::Notice {
    let member = fixture.second;
    assign_footer(fixture, coordinator, &code(fixture, member)).await;
    notices::handle_notice(state, notices.try_recv().unwrap()).await;
    let finished = next_done(done).await;
    assert_eq!(finished.agent_id, member);
    handle_work_done(state, finished).await;
    let report = notices.try_recv().unwrap();
    assert_eq!(report.to, coordinator);
    report
}

/// Whether one of `coordinator`'s prompts is the member's reply.
fn heard_the_reply(state: &LoopState<'_>, fixture: &Fixture, coordinator: AgentId) -> bool {
    let worker = code(fixture, fixture.second);
    user_texts(state, coordinator)
        .iter()
        .any(|text| text.contains(&format!("{worker} replied: Footer")))
}

#[tokio::test]
async fn a_coordinator_stopped_while_idle_still_takes_its_members_reports() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, UiEvent::Cancel(coordinator.to_hex()), &links).await;
    assert!(!state.hub.inbox.is_stopped(coordinator), "it stays on");

    let report = members_report(&fixture, &mut state, &mut done, &mut notices, coordinator).await;
    notices::handle_notice(&mut state, report).await;
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, coordinator, "the report runs a turn");
    handle_work_done(&mut state, finished).await;
    assert!(heard_the_reply(&state, &fixture, coordinator));
}

#[tokio::test]
async fn mail_for_a_coordinator_stopped_mid_turn_waits_for_that_turn_then_runs() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let report = members_report(&fixture, &mut state, &mut done, &mut notices, coordinator).await;

    let slow = message(coordinator, "Plan the slow relaunch.", false);
    handle_ui_event(&mut state, slow, &links).await;
    assert!(state.hub.is_running(coordinator));
    handle_ui_event(&mut state, UiEvent::Cancel(coordinator.to_hex()), &links).await;
    assert!(
        state.hub.inbox.is_stopped(coordinator),
        "nothing new goes into the turn it stops"
    );

    notices::handle_notice(&mut state, report).await;
    assert_eq!(state.queued.len(coordinator), 1, "the report waits");

    let stopped = next_done(&mut done).await;
    assert_eq!(stopped.agent_id, coordinator);
    fixture.gate.add_permits(1);
    handle_work_done(&mut state, stopped).await;
    assert!(!state.hub.inbox.is_stopped(coordinator));
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, coordinator, "the report ran next");
    handle_work_done(&mut state, finished).await;
    assert!(heard_the_reply(&state, &fixture, coordinator));
}

#[tokio::test]
async fn a_coordinator_stopped_on_its_machine_takes_mail_once_that_turn_ended() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let report = members_report(&fixture, &mut state, &mut done, &mut notices, coordinator).await;

    state.cloud.start_turn(coordinator);
    handle_ui_event(&mut state, UiEvent::Cancel(coordinator.to_hex()), &links).await;
    assert!(
        state.hub.inbox.is_stopped(coordinator),
        "its machine winds down"
    );
    notices::handle_notice(&mut state, report).await;
    assert_eq!(state.queued.len(coordinator), 1, "the report waits");

    let ended = cloud::Ended::Turn(coordinator, Some(stopped_outcome()));
    cloud::handle_ended(&mut state, ended).await;
    assert!(!state.hub.inbox.is_stopped(coordinator));
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, coordinator, "the report ran next");
    handle_work_done(&mut state, finished).await;
    assert!(heard_the_reply(&state, &fixture, coordinator));
}

#[tokio::test]
async fn a_coordinator_saved_as_stopped_comes_back_after_a_restart() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    crate::event_loop::inbox::restore_saved(&mut state).await;
    // As an earlier build left them.
    state.hub.inbox.set_stopped(coordinator, true);
    state.hub.inbox.set_stopped(member, true);

    restart(&mut state, &mut notices).await;
    assert!(!state.hub.inbox.is_stopped(coordinator), "back on");
    assert!(state.hub.inbox.is_stopped(member), "a member's stop lasts");
}

#[tokio::test]
async fn a_members_stop_still_lasts() {
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, UiEvent::Cancel(member.to_hex()), &links).await;
    assert!(state.hub.inbox.is_stopped(member));
}

#[tokio::test]
async fn with_the_setting_off_a_coordinators_stop_lasts_and_drops_its_mail() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    crate::event_loop::inbox::restore_saved(&mut state).await;
    state.hub.inbox.always_on.set(false);
    let report = members_report(&fixture, &mut state, &mut done, &mut notices, coordinator).await;

    handle_ui_event(&mut state, UiEvent::Cancel(coordinator.to_hex()), &links).await;
    assert!(state.hub.inbox.is_stopped(coordinator));
    notices::handle_notice(&mut state, report).await;
    assert!(!state.hub.is_running(coordinator));
    assert_eq!(state.queued.len(coordinator), 0);

    restart(&mut state, &mut notices).await;
    assert!(
        state.hub.inbox.is_stopped(coordinator),
        "kept across a restart"
    );
}

#[tokio::test]
async fn the_users_archive_still_puts_a_coordinator_away() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);

    let archive = UiEvent::ArchiveAgent(coordinator.to_hex());
    handle_ui_event(&mut state, archive, &links).await;
    assert!(lock_registry_agent(&fixture, coordinator).archived);
}
