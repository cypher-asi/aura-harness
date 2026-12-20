//! Assignments and the member's flow: one that arrives while its member
//! builds leaves the build alone, work that follows on from what a member
//! did starts in the mode it builds in, and a new task still plans first.
//!
//! The bug: every assignment reset its member to "plans first" as it
//! arrived. A second one sent while the first was being built dropped the
//! build's ship step, and the turn that took it up went into plan mode on
//! top of built, uncommitted work that the member could then neither
//! commit nor ship.

use super::factory_restart::{assigned, shipped_to_origin, through_the_plan};
use super::finished_members::run_out;
use super::inbox::{channel_with_member, code};
use super::*;
use crate::event_loop::factory::flow::Stage;
use crate::event_loop::inbox::{self as owed, assign, AssignArgs};
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::lock;
use aura_exec_tools::DeliveryMode;

/// A task the scripted model answers with plain text: no plan, no
/// question.
const ANSWERED: &str = "Note the footer's colours in the README";

/// The coordinator assigns `prompt` to the member whose code is `worker`,
/// to wait in its queue while it is busy, as `fresh` work or not.
async fn assign_more(
    fixture: &Fixture,
    coordinator: AgentId,
    worker: &str,
    prompt: &str,
    fresh: bool,
) -> String {
    let args = AssignArgs {
        to: Some(worker.to_lowercase()),
        subject: "Footer".to_string(),
        prompt: prompt.to_string(),
        fresh: Some(fresh),
        delivery: Some(DeliveryMode::Queue),
        ..AssignArgs::default()
    };
    assign(&fixture.hub, coordinator, args).await.unwrap()
}

/// The next assignment on its way to `member`.
fn next_assignment(notices: &mut mpsc::UnboundedReceiver<Notice>, member: AgentId) -> Notice {
    std::iter::from_fn(|| notices.try_recv().ok())
        .find(|notice| notice.to == member)
        .expect("an assignment for the member")
}

/// Whether `shown` put `agent`'s chat in plan mode.
fn went_to_plan_mode(shown: &[(Option<String>, UiCommand)], agent: AgentId) -> bool {
    let hex = agent.to_hex();
    shown.iter().any(|(to, command)| {
        to.as_deref() == Some(hex.as_str())
            && matches!(command, UiCommand::SetMode(PermissionMode::Plan))
    })
}

#[tokio::test]
async fn an_assignment_that_arrives_mid_build_leaves_the_build_to_ship() {
    let (fixture, mut commands) = fixture();
    let origin = tempfile::tempdir().unwrap();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = assigned(&fixture, &mut state, &mut notices, origin.path()).await;
    through_the_plan(&mut state, &mut done, member).await;
    let _ = drain(&mut commands);

    // More work on the task comes while its build runs, and waits.
    let worker = code(&fixture, member);
    assign_more(
        &fixture,
        coordinator,
        &worker,
        "Also the header links.",
        false,
    )
    .await;
    let more = next_assignment(&mut notices, member);
    notices::handle_notice(&mut state, more).await;
    assert_eq!(
        state.hub.factory_flows.stage(member),
        Some(Stage::Building),
        "the build under way is not sent back to planning"
    );
    assert_eq!(state.hub.mode_of(member), PermissionMode::Agent);

    run_out(&mut state, &mut done, member).await;
    assert!(
        shipped_to_origin(origin.path()),
        "what it built was shipped"
    );
    assert!(
        !went_to_plan_mode(&drain(&mut commands), member),
        "and the work that followed never put it in plan mode"
    );
    assert_ne!(state.hub.mode_of(member), PermissionMode::Plan);
    assert_eq!(state.hub.factory_flows.stage(member), None, "all done");
    assert_eq!(state.hub.inbox.owed_by(member), 0, "both reported");
}

/// A channel whose member, at `yolo`, did its first task ([`ANSWERED`])
/// and was archived for it, then brought back. Returns the coordinator.
async fn member_with_a_finished_task(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    notices: &mut mpsc::UnboundedReceiver<Notice>,
) -> AgentId {
    let coordinator = channel_with_member(fixture).await;
    let member = fixture.second;
    state.hub.set_permissions(member, yolo());
    owed::restore_saved(state).await;
    let worker = code(fixture, member);
    super::inbox::assign_footer_asking(fixture, coordinator, &worker, ANSWERED).await;
    let first = next_assignment(notices, member);
    notices::handle_notice(state, first).await;
    assert_eq!(
        state.hub.mode_of(member),
        PermissionMode::Plan,
        "a member's first assignment is a new task: it plans first"
    );
    run_out(state, done, member).await;
    assert!(lock(&state.hub.registry).find(member).unwrap().archived);
    let back = agents::restore_archived(&state.hub, member).await;
    assert!(back.unwrap(), "brought back from the Archive");
    coordinator
}

#[tokio::test]
async fn work_that_follows_on_starts_in_build_mode_whatever_was_left_behind() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator =
        member_with_a_finished_task(&fixture, &mut state, &mut done, &mut notices).await;
    // Plan mode left behind by earlier turns, with no task to plan.
    let approval = state.hub.permissions_of(member).approval;
    let left = Permissions::new(PermissionMode::Plan, approval);
    state.hub.set_permissions(member, left);
    let calls = fixture.sent_by(member).len();
    let _ = drain(&mut commands);

    let worker = code(&fixture, member);
    assign_more(&fixture, coordinator, &worker, "Tidy the wording.", false).await;
    let more = next_assignment(&mut notices, member);
    notices::handle_notice(&mut state, more).await;
    assert_eq!(
        state.hub.mode_of(member),
        PermissionMode::Agent,
        "out of plan mode as its turn starts"
    );
    assert_eq!(
        state.hub.factory_flows.stage(member),
        Some(Stage::Building),
        "it builds, and is asked to ship what it built"
    );
    run_out(&mut state, &mut done, member).await;

    let sent = fixture.sent_by(member);
    assert!(sent.len() > calls, "its turn ran");
    assert!(
        sent[calls..]
            .iter()
            .all(|call| !call.system.contains("<plan_mode>")),
        "no call of it was told to plan"
    );
    assert!(!went_to_plan_mode(&drain(&mut commands), member));
    assert_ne!(state.hub.mode_of(member), PermissionMode::Plan);
    assert_eq!(state.hub.inbox.owed_by(member), 0, "its report went out");
}

#[tokio::test]
async fn fresh_work_is_a_new_task_and_plans_first() {
    let (fixture, _commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator =
        member_with_a_finished_task(&fixture, &mut state, &mut done, &mut notices).await;
    assert_ne!(state.hub.mode_of(member), PermissionMode::Plan);

    let worker = code(&fixture, member);
    let task = "Design the login flow";
    assign_more(&fixture, coordinator, &worker, task, true).await;
    let fresh = next_assignment(&mut notices, member);
    notices::handle_notice(&mut state, fresh).await;
    assert_eq!(state.hub.mode_of(member), PermissionMode::Plan);
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Planning));
    run_out(&mut state, &mut done, member).await;
}

#[tokio::test]
async fn an_archived_member_comes_back_with_no_task_to_plan_and_out_of_plan_mode() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    // Its typed task is being planned: it asked a question and waits.
    let task = message(member, "Collapse the members' subagents", true);
    handle_ui_event(&mut state, task, &links).await;
    run_out(&mut state, &mut done, member).await;
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Planning));
    assert_eq!(state.hub.mode_of(member), PermissionMode::Plan);

    let archived = agents::archive_member(&mut state, coordinator, member).await;
    assert_eq!(archived.as_deref(), Ok("archived"));
    assert_eq!(state.hub.factory_flows.stage(member), None);
    assert_eq!(state.hub.mode_of(member), PermissionMode::Agent);

    assert!(agents::restore_archived(&state.hub, member).await.unwrap());
    assert_eq!(
        state.hub.mode_of(member),
        PermissionMode::Agent,
        "back, and free to build"
    );
}
