//! A member a spent plan holds shows as held wherever its coordinator
//! looks, and its channel hears of it once: not again when a sign-in
//! lets the hold go, only once a call of its own worked. Another agent's
//! call working doesn't let it go before the reset its limit named.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::coordinator_view::notify::GATHER;
use crate::event_loop::coordinator_view::troubles;
use crate::event_loop::recover::{self, Trouble};
use std::time::Instant;

const LIMIT: &str =
    "node n1 turn failed: Claude plan limit reached (weekly window); it resets in 3d 4h.";

/// End `member`'s cloud turn on the spent plan.
async fn spend_plan(state: &mut LoopState<'_>, member: AgentId) {
    subagents::lock(&state.hub.cloud_turns).insert(member);
    let outcome = cloud::TurnOutcome {
        failure: Some(LIMIT.to_string()),
        messages: None,
        said: None,
    };
    cloud::handle_ended(state, cloud::Ended::Turn(member, Some(outcome))).await;
}

/// The posts in `member`'s channel.
fn posts(state: &LoopState<'_>, member: AgentId) -> Vec<String> {
    let (channel_id, _) = crate::event_loop::inbox::member_channel(&state.hub, member).unwrap();
    let store = state.hub.channels.as_ref().unwrap();
    let posts = store.posts(&channel_id, None).unwrap();
    posts.into_iter().map(|post| post.text).collect()
}

/// Flush what waited a whole gather window.
async fn flush(state: &LoopState<'_>) {
    troubles::flush_at(state, Instant::now() + GATHER).await;
}

#[tokio::test]
async fn a_member_held_on_a_spent_plan_shows_held_and_its_channel_hears_once() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();
    let before = channels::members_now(&state.hub, coordinator).unwrap();
    assert!(before.contains(": free"), "{before}");

    spend_plan(&mut state, member).await;
    assert!(state.hub.recovery.plan_wait(member).is_some());
    assert_eq!(state.hub.inbox.owed_by(member), 1, "its work waits");
    let view = crate::event_loop::standing::state_of(&state.hub, member);
    assert_eq!(view.state, "waiting on a plan limit");
    let now = channels::members_now(&state.hub, coordinator).unwrap();
    assert_eq!(now.replace(": held: plan limit", ": free"), before);
    assert_eq!(now.len() - before.len(), 12, "only its state word grows");
    let said =
        assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "and this").await;
    assert!(said.contains("held on a plan limit"), "{said}");
    let _second = notices.try_recv().unwrap();

    // Nothing before the gather window is over; then one post, which no
    // model reads, and no notice: only the user can fix a spent plan.
    troubles::flush_due(&state).await;
    assert!(posts(&state, member).is_empty());
    flush(&state).await;
    let posted = posts(&state, member);
    assert_eq!(posted.len(), 1, "{posted:?}");
    assert!(
        posted[0].contains("waiting on a plan limit"),
        "{}",
        posted[0]
    );
    assert!(notices.try_recv().is_err(), "no turn for the coordinator");

    // Held again as the plan is still spent: nothing new.
    let spent = Trouble::PlanLimit(LIMIT.to_string());
    assert!(recover::hold_turn(&state, member, &spent).await);
    flush(&state).await;
    assert_eq!(posts(&state, member).len(), 1);

    // The coordinator's call works, which says nothing of the member's
    // account: it waits for the reset its limit named.
    recover::model_worked(&mut state, coordinator).await;
    assert!(state.hub.recovery.plan_wait(member).is_some());
    assert!(!state.hub.is_running(member));
    // An account is linked: the hold goes, but the member wasn't heard
    // from, so it is still told of.
    recover::signed_in(&mut state).await;
    assert!(state.hub.recovery.plan_wait(member).is_none());
    assert!(state.hub.coordinated.troubles.told(member));
    // Its own call works as it carries on: its next hold is news.
    while state.hub.is_running(member) {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    assert!(!state.hub.coordinated.troubles.told(member));
}
