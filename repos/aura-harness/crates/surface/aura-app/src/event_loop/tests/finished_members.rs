//! Members whose work is finished stay finished: out of the factory's
//! flow and out of plan mode, also after a restart. The bug: a task the
//! model answered without a plan and without a question left its member
//! "planning" for good, so its next turn, and every reopen, put it back
//! in plan mode.

use super::factory_restart::{settle_restore, ship_ready};
use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::inbox as owed;
use crate::event_loop::subagents::lock;
use aura_ui::{ApprovalLevel, PermissionMode};

/// A task the scripted model answers with plain text, no plan, no
/// question ([`super::fixture`]'s "Done.").
const ANSWERED: &str = "Note the footer's colours in the README";

/// Handle every turn of `member` until it has nothing left to do.
async fn run_out(state: &mut LoopState<'_>, done: &mut mpsc::Receiver<WorkDone>, member: AgentId) {
    while state.hub.is_running(member) {
        let finished = next_done(done).await;
        handle_work_done(state, finished).await;
    }
}

#[tokio::test]
async fn a_task_finished_without_a_plan_leaves_plan_mode_and_the_flow() {
    let (fixture, _commands) = fixture();
    let origin = tempfile::tempdir().unwrap();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    ship_ready(&fixture.workspace, origin.path());
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let allowed = Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo);
    state.hub.set_permissions(member, allowed);
    owed::restore_saved(&mut state).await;

    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), ANSWERED).await;
    let assignment = notices.try_recv().unwrap();
    notices::handle_notice(&mut state, assignment).await;
    assert_eq!(
        state.hub.mode_of(member),
        PermissionMode::Plan,
        "it plans first"
    );
    run_out(&mut state, &mut done, member).await;

    assert_eq!(
        state.hub.factory_flows.stage(member),
        None,
        "a task that needed no plan is done"
    );
    assert_ne!(
        state.hub.mode_of(member),
        PermissionMode::Plan,
        "and its member is out of plan mode"
    );
    assert_eq!(state.hub.inbox.owed_by(member), 0, "its report went out");
}

#[tokio::test]
async fn a_member_whose_task_is_done_moves_to_the_channels_archive() {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let allowed = Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo);
    state.hub.set_permissions(member, allowed);
    owed::restore_saved(&mut state).await;

    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), ANSWERED).await;
    let assignment = notices.try_recv().unwrap();
    notices::handle_notice(&mut state, assignment).await;
    run_out(&mut state, &mut done, member).await;

    assert_eq!(state.hub.inbox.owed_by(member), 0, "its report went out");
    assert!(
        lock(&state.hub.registry).find(member).unwrap().archived,
        "then it was archived: its task is done"
    );
    assert!(!state.hub.is_running(member), "nothing started after");
    let summaries = crate::event_loop::channels::channel_summaries(&state.hub)
        .await
        .unwrap();
    let listed = |members: &[aura_ui::events::AgentSummary]| {
        members.iter().any(|row| row.id == member.to_hex())
    };
    assert!(!listed(&summaries[0].members));
    assert!(listed(&summaries[0].archived_members), "under ARCHIVE");
    let shown = drain(&mut commands);
    assert!(shown.iter().any(|(_, c)| matches!(
        c,
        UiCommand::ShowMessage(m) if m.content == crate::event_loop::agents::ARCHIVED_DONE
    )));
}

#[tokio::test]
async fn a_member_whose_task_is_open_or_was_typed_is_not_archived() {
    use crate::event_loop::agents::archive_finished;
    use crate::event_loop::factory::flow::TurnEnd;
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    let unshipped = TurnEnd {
        ok: true,
        wrote_plan: None,
        shipped: false,
        asked: false,
    };
    let shipped = TurnEnd {
        shipped: true,
        ..unshipped
    };
    let flows = &state.hub.factory_flows;
    // A task the user typed into its chat, built and shipped.
    flows.assign(member);
    flows.build_unplanned(member);
    flows.turn_ended(member, shipped);
    assert!(!archive_finished(&mut state, member).await, "typed");

    // A task handed out to it, built but not shipped: the work waits.
    let flows = &state.hub.factory_flows;
    flows.hand_out(member);
    flows.build_unplanned(member);
    flows.turn_ended(member, unshipped);
    assert!(!archive_finished(&mut state, member).await, "unshipped");

    // Done, but another assignment waits for it.
    state.hub.factory_flows.turn_ended(member, shipped);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), ANSWERED).await;
    assert!(!archive_finished(&mut state, member).await, "owes a report");
    assert!(!lock(&state.hub.registry).find(member).unwrap().archived);
}

#[tokio::test]
async fn a_finished_member_saved_as_planning_is_not_put_back_in_plan_mode() {
    use crate::event_loop::factory::flow::{FlowRecord, Stage};
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    // The app starts and the inbox finds its file, as every run's does.
    owed::restore_saved(&mut state).await;
    // An earlier build saved this member as planning, its turn over and
    // nothing owed: its task ended though the stage never did.
    state.hub.factory_flows.restore(&[FlowRecord {
        agent: member,
        stage: Stage::Planning,
        plan: None,
        prompt: Some("old task".into()),
        pending: false,
        handed_out: false,
    }]);
    owed::save_now(&state).await;
    let restored = settle_restore(&mut state, member).await;

    assert!(
        restored.queued_agents().is_empty(),
        "no planning turn queued"
    );
    assert_eq!(
        state.hub.factory_flows.stage(member),
        None,
        "the stale stage is gone"
    );
    assert_ne!(state.hub.mode_of(member), PermissionMode::Plan);
}

#[tokio::test]
async fn a_planning_member_whose_work_is_given_up_leaves_plan_mode() {
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let hub = &fixture.hub;
    hub.factory_flows.assign(member);
    assert!(hub.factory_flows.begin(member).is_some(), "it plans");
    let plan = Permissions::new(PermissionMode::Plan, ApprovalLevel::Yolo);
    hub.set_permissions(member, plan);

    // Its start failed, or it stalled: nothing will plan again.
    crate::event_loop::factory::hooks::give_up_flow(hub, member).await;
    assert_eq!(hub.factory_flows.stage(member), None);
    assert_ne!(
        hub.mode_of(member),
        PermissionMode::Plan,
        "out of plan mode"
    );
}
