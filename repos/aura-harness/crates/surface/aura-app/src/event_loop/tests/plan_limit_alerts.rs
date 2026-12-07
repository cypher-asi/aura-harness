//! A plan limit only the user lifts is told at once: one channel post and
//! one coordinator notice per account and limit window, members joining
//! quietly, and the hold clearing at the reset.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::coordinator_view::plan_holds::{HoldKey, OpenHold};
use crate::event_loop::notices::Notice;
use crate::event_loop::recover::{self, Trouble};

const SPENT: &str = "node n1 turn failed: ChatGPT plan limit reached (weekly window); it resets \
                     in 6d 9h. (account: OpenAI ChatGPT Pro, 1@fact0ry.com)";

fn spent() -> Trouble {
    Trouble::PlanLimit(SPENT.to_string())
}

/// The posts in channel `#site`, which `member` is in.
fn posts(state: &LoopState<'_>, member: AgentId) -> Vec<String> {
    let (channel_id, _, _) = crate::event_loop::inbox::member_channel(&state.hub, member).unwrap();
    let store = state.hub.channels.as_ref().unwrap();
    let posts = store.posts(&channel_id, None).unwrap();
    posts.into_iter().map(|post| post.text).collect()
}

/// The open holds of `member`'s channel.
fn open_holds(state: &LoopState<'_>, member: AgentId) -> Vec<(HoldKey, OpenHold)> {
    let (channel_id, _, _) = crate::event_loop::inbox::member_channel(&state.hub, member).unwrap();
    state.hub.coordinated.plan_holds.of_channel(&channel_id)
}

/// Every notice waiting.
fn waiting(notices: &mut tokio::sync::mpsc::UnboundedReceiver<Notice>) -> Vec<Notice> {
    std::iter::from_fn(|| notices.try_recv().ok()).collect()
}

/// A second member of the coordinator's channel, with its code.
fn another_member(fixture: &Fixture, coordinator: AgentId) -> (AgentId, String) {
    let agent = subagents::lock(&fixture.hub.registry)
        .create(Some("Other".to_string()))
        .unwrap()
        .agent_id();
    let member = lock_registry_agent(fixture, agent);
    channels::join_parent_channel(&fixture.hub, coordinator, &member).unwrap();
    (agent, member.code.unwrap())
}

#[tokio::test]
async fn the_first_member_held_alerts_at_once_and_the_next_joins_quietly() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let (first, first_code) = (fixture.second, code(&fixture, fixture.second));
    let (second, second_code) = another_member(&fixture, coordinator);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &first_code, "fix it").await;
    assign_footer_asking(&fixture, coordinator, &second_code, "and this").await;
    assert_eq!(waiting(&mut notices).len(), 2, "the assignments");

    assert!(recover::hold_turn(&state, first, &spent()).await);
    let posted = posts(&state, first);
    assert_eq!(posted.len(), 1, "{posted:?}");
    let alert = &posted[0];
    for said in [
        "Plan limit reached on OpenAI ChatGPT Pro, 1@fact0ry.com (weekly window):",
        &format!("- Held: {first_code}\n"),
        "- Resets in 6d 9h",
        "link another ChatGPT account, allow zOS credits for them",
        "or wait.",
    ] {
        assert!(alert.contains(said), "{said:?} in {alert}");
    }
    let told = waiting(&mut notices);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].to, coordinator);
    assert!(told[0].inbox.is_none(), "a harness notice");
    assert!(
        told[0].prompt.starts_with(alert.as_str()),
        "{}",
        told[0].prompt
    );
    let (key, _) = &open_holds(&state, first)[0];
    assert_eq!(told[0].topic.as_deref(), Some(key.topic().as_str()));

    // A second member on the same account and window joins quietly.
    assert!(recover::hold_turn(&state, second, &spent()).await);
    assert!(recover::hold_turn(&state, first, &spent()).await);
    assert_eq!(posts(&state, first).len(), 1, "no new alert");
    assert!(waiting(&mut notices).is_empty(), "no new notice");
    let holds = open_holds(&state, first);
    assert_eq!(holds.len(), 1);
    let members: Vec<AgentId> = holds[0].1.members.iter().map(|h| h.member).collect();
    assert_eq!(members, [first, second]);
}

#[tokio::test]
async fn the_hold_clears_at_the_reset_and_the_next_limit_alerts_again() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();
    assert!(recover::hold_turn(&state, member, &spent()).await);
    let _alert = notices.try_recv().unwrap();
    let (key, hold) = open_holds(&state, member).remove(0);
    let reset = hold.resets_at.expect("the limit names its reset");

    recover::tick_at(&mut state, reset - 1).await;
    assert_eq!(open_holds(&state, member).len(), 1, "not before its reset");
    recover::tick_at(&mut state, reset).await;
    assert!(
        open_holds(&state, member).is_empty(),
        "cleared at the reset"
    );
    let cleared = waiting(&mut notices);
    let line = (cleared.iter())
        .find(|notice| notice.topic.as_deref() == Some(key.topic().as_str()))
        .expect("the coordinator's notice is dropped");
    assert_eq!(line.to, coordinator);
    assert!(line.prompt.is_empty(), "a line, no turn: {line:?}");
    assert!(line.shown.contains("has reset"), "{}", line.shown);

    // The member carries on, and its report goes back.
    while state.hub.is_running(member) {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    let _report = waiting(&mut notices);
    assert_eq!(state.hub.inbox.owed_by(member), 0);

    // The next window's limit is news, even for a member owing nothing:
    // it isn't held, but the account is spent.
    assert!(!recover::hold_turn(&state, member, &spent()).await);
    let alerts: Vec<String> = (posts(&state, member).into_iter())
        .filter(|post| post.starts_with("Plan limit reached"))
        .collect();
    assert_eq!(alerts.len(), 2, "{alerts:?}");
    assert!(
        alerts[1].contains("- Stopped, no work waiting: ")
            && alerts[1].contains("- Resets in 6d 9h."),
        "{}",
        alerts[1]
    );
    let told = waiting(&mut notices);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(!told[0].prompt.is_empty());
}
