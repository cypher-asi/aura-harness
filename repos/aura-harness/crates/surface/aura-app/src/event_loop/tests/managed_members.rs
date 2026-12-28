//! A coordinator's `manage_members` on the loop: a member it archives
//! owes it nothing and tells it nothing, and comes back; a held member it
//! retries carries on, once in a while; a working one is stopped, not
//! archived, again without a word to the coordinator. The user's Retry,
//! from the agent's menu, is the same retry, on the same rate limit.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::agents::handle_member_ask;
use crate::event_loop::coordinator_view::members::{MemberAction, MemberAsk};
use crate::event_loop::inbox::{archived_member, channel_member};
use crate::event_loop::recover::{self, Trouble};
use tokio::sync::oneshot;

const LIMIT: &str = "Claude plan limit reached (weekly window); it resets in 3d 4h.";

/// Do `action` to `members` as `coordinator`. Returns each one's outcome.
async fn act(
    state: &mut LoopState<'_>,
    coordinator: AgentId,
    action: MemberAction,
    members: &[AgentId],
) -> Vec<Result<String, String>> {
    let (reply, answer) = oneshot::channel();
    let ask = MemberAsk {
        action,
        by: coordinator,
        members: members.to_vec(),
        reason: Some("its work landed".to_string()),
        reply,
    };
    handle_member_ask(state, ask).await;
    answer.await.unwrap()
}

#[tokio::test]
async fn a_coordinator_cannot_manage_another_owners_placed_member() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let dir = tempfile::tempdir().unwrap();
    let hub = super::held_members::hub_placing(member, dir.path());
    let mut placement = hub.placed_agent(member).unwrap();
    placement.owner = Some(aura_core_auth::Owner::Zid {
        user_id: "other-account".into(),
    });
    placement.owner_name = Some("Other account".into());
    aura_engine_cloud::hub::test_support::insert_placement(&hub, member.to_hex(), placement);
    state.cloud = cloud::CloudState::with_hub(hub);
    state.cloud.start_turn(member);
    for action in [
        MemberAction::Stop,
        MemberAction::Retry,
        MemberAction::Unarchive,
        MemberAction::FallbackZos,
        MemberAction::FallbackOff,
    ] {
        let outcomes = act(&mut state, coordinator, action, &[member]).await;
        let [Err(why)] = outcomes.as_slice() else {
            panic!("{action:?} should have been refused, got {outcomes:?}");
        };
        assert!(why.contains("Other account"), "{action:?}: {why}");
    }
    assert!(!state.hub.inbox.is_stopped(member));
}

#[tokio::test]
async fn a_saved_member_without_a_claim_must_reconnect_before_reporting_success() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let dir = tempfile::tempdir().unwrap();
    let hub = super::held_members::hub_placing(member, dir.path());
    state.cloud = cloud::CloudState::with_hub(hub.clone());
    let result = act(&mut state, coordinator, MemberAction::MoveCloud, &[member]).await;
    let [Ok(note)] = result.as_slice() else {
        panic!("expected a reconnect request, got {result:?}");
    };
    assert!(note.contains("Move requested"), "{note}");
    assert!(hub.ready_placement_identity(member).is_none());
    assert!(!subagents::lock(&fixture.hub.cloud_members).contains(&member));
}

#[tokio::test]
async fn an_already_local_move_pins_the_member_and_a_refusal_preserves_it() {
    use aura_store_db::ChannelPlacement;

    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let local = act(&mut state, coordinator, MemberAction::MoveLocal, &[member]).await;
    assert_eq!(local, [Ok("already local".into())]);
    let check_local = || {
        let store = fixture.hub.channels.as_ref().unwrap();
        let channel = store.channel_of(&member).unwrap().unwrap();
        let row = store
            .members(&channel)
            .unwrap()
            .into_iter()
            .find(|row| row.agent_id == member)
            .unwrap();
        assert_eq!(row.placement, Some(ChannelPlacement::Local));
        assert!(!subagents::lock(&fixture.hub.cloud_members).contains(&member));
        let loaded =
            channels::load_channels(Some(store), &mut subagents::lock(&fixture.hub.registry));
        assert!(!loaded.cloud.contains(&member));
    };
    check_local();
    state.cloud.begin_test_move(member);
    let refused = act(&mut state, coordinator, MemberAction::MoveCloud, &[member]).await;
    let [Err(why)] = refused.as_slice() else {
        panic!("expected one refused move, got {refused:?}");
    };
    assert!(why.contains("starting or moving"), "{why}");
    check_local();
}

fn archived(state: &LoopState<'_>, agent: AgentId) -> bool {
    subagents::lock(&state.hub.registry)
        .find(agent)
        .unwrap()
        .archived
}

#[tokio::test]
async fn an_archived_member_tells_its_coordinator_nothing_and_comes_back() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let name = code(&fixture, member);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &name, "fix it").await;
    let _assignment = notices.try_recv().unwrap();

    let stopped = act(&mut state, coordinator, MemberAction::Stop, &[member]).await;
    assert_eq!(stopped, [Err("it isn't working".to_string())]);
    let archive = act(&mut state, coordinator, MemberAction::Archive, &[member]).await;
    assert_eq!(archive, [Ok("archived".to_string())]);
    assert!(archived(&state, member));
    assert_eq!(state.hub.inbox.owed_by(member), 0);
    assert!(notices.try_recv().is_err(), "no turn for the coordinator");
    let hub = &state.hub;
    assert!(channel_member(hub, coordinator, &name).await.is_err());
    let found = archived_member(hub, coordinator, &name).await;
    assert_eq!(found, Ok((member, name.clone())));

    let again = act(&mut state, coordinator, MemberAction::Archive, &[member]).await;
    assert_eq!(again, [Err("it is archived already".to_string())]);
    let back = act(&mut state, coordinator, MemberAction::Unarchive, &[member]).await;
    assert!(back[0].is_ok(), "{back:?}");
    assert!(!archived(&state, member));
    let hub = &state.hub;
    assert!(channel_member(hub, coordinator, &name).await.is_ok());

    let off = act(
        &mut state,
        coordinator,
        MemberAction::FallbackOff,
        &[member],
    )
    .await;
    assert!(off[0].is_ok(), "{off:?}");
    assert!(state.hub.status.plan_fallbacks.is_chosen(member));
}

#[tokio::test]
async fn a_held_member_is_retried_once_in_a_while_and_a_working_one_is_stopped_not_archived() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();
    let spent = Trouble::PlanLimit(LIMIT.to_string());
    assert!(recover::hold_turn(&state, member, &spent).await);
    let plan_limit = notices
        .try_recv()
        .expect("the coordinator hears of the limit");
    assert_eq!(plan_limit.to, coordinator);
    let troubles = &state.hub.coordinated.troubles;
    assert!(troubles.told(member));

    let retried = act(&mut state, coordinator, MemberAction::Retry, &[member]).await;
    let answer = "retried now; you'll hear if it is held again";
    assert_eq!(retried, [Ok(answer.to_string())]);
    assert!(state.hub.recovery.plan_wait(member).is_none());
    assert!(state.hub.is_running(member), "it carries on");
    let troubles = &state.hub.coordinated.troubles;
    assert!(!troubles.told(member), "a hold after the retry is news");
    let again = act(&mut state, coordinator, MemberAction::Retry, &[member]).await;
    let soon = again[0].as_ref().unwrap_err();
    assert!(soon.contains("try again in 10 min"), "{soon}");

    let archive = act(&mut state, coordinator, MemberAction::Archive, &[member]).await;
    let busy = archive[0].as_ref().unwrap_err();
    assert!(busy.contains("it is working"), "{busy}");
    let stopped = act(&mut state, coordinator, MemberAction::Stop, &[member]).await;
    assert!(stopped[0].is_ok(), "{stopped:?}");
    while state.hub.is_running(member) {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    assert_eq!(state.hub.inbox.owed_by(member), 0, "taken back");
    assert!(notices.try_recv().is_err(), "no turn for the coordinator");
}

#[tokio::test]
async fn retry_that_immediately_holds_again_notifies_the_coordinator_once() {
    use crate::event_loop::coordinator_view::troubles;
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    subagents::lock(&state.hub.cloud_members).insert(member);
    subagents::lock(&state.hub.hidden_members).remove(&member);
    state.cloud.begin_test_start(&state.hub, member);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    state.cloud.fail_test_placement(
        member,
        aura_engine_cloud::CloudError::FreshSignInRequired("grant expired".into()),
    );
    cloud::handle_ended(&mut state, cloud::Ended::Move(member)).await;
    let due = || std::time::Instant::now() + troubles::GATHER;
    troubles::flush_at(&state, due()).await;
    assert_eq!(notices.try_recv().unwrap().to, coordinator);

    // The fixture has no connection. Retry enters another hold immediately.
    let result = act(&mut state, coordinator, MemberAction::Retry, &[member]).await;
    assert!(result[0].is_ok(), "{result:?}");
    assert!(state.hub.recovery.manual_start_wait(member));
    troubles::flush_at(&state, due()).await;
    let held = notices.try_recv().unwrap();
    assert_eq!(held.to, coordinator);
    assert!(held.prompt.contains("still queued"));
    assert!(held.inbox.is_none());
    assert!(notices.try_recv().is_err());
    assert_eq!(state.queued.len(member), 1);
    assert_eq!(state.hub.inbox.owed_by(member), 1);
}

#[tokio::test]
async fn the_users_retry_lets_a_held_member_go_on_the_coordinators_limit() {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();
    let retry = || UiEvent::RetryAgent(member.to_hex());

    handle_ui_event(&mut state, retry(), &links).await;
    let shown = format!("{:?}", drain(&mut commands));
    assert!(
        shown.contains("Could not retry") && shown.contains("isn't held"),
        "{shown}"
    );

    let spent = Trouble::PlanLimit(LIMIT.to_string());
    assert!(recover::hold_turn(&state, member, &spent).await);
    handle_ui_event(&mut state, retry(), &links).await;
    assert!(state.hub.recovery.plan_wait(member).is_none(), "let go");
    assert!(state.hub.is_running(member), "it carries on");
    let shown = format!("{:?}", drain(&mut commands));
    assert!(shown.contains("Retried"), "{shown}");

    let again = act(&mut state, coordinator, MemberAction::Retry, &[member]).await;
    let soon = again[0].as_ref().unwrap_err();
    assert!(
        soon.contains("try again in 10 min"),
        "one limit for both: {soon}"
    );
}

#[tokio::test]
async fn a_cloud_coordinator_cannot_pin_an_unplaced_member_to_the_hub() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    fixture.hub.set_hub_mode(crate::hub_mode::HubMode::Cloud);
    let member = fixture.second;
    subagents::lock(&fixture.hub.cloud_members).insert(member);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let result = act(&mut state, coordinator, MemberAction::MoveLocal, &[member]).await;
    assert_eq!(result, [Err(crate::hub_mode::RUNS_NO_AGENTS.to_string())]);
    assert!(subagents::lock(&fixture.hub.cloud_members).contains(&member));
}
