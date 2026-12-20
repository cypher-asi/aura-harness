//! Which assignments are new tasks, which plan first, and which follow on
//! from what their member did, which build.

use super::super::*;
use super::support::{code_of, new_channel, start, to_member};
use crate::event_loop::channels::create_channel;
use crate::event_loop::subagents::tests::fixture;

/// The message of the work `coordinator` assigns with `args`.
async fn sent(
    hub: &Arc<AgentHub>,
    coordinator: AgentId,
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<Notice>,
    args: AssignArgs,
) -> String {
    assign(hub, coordinator, args)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    notices.try_recv().unwrap().prompt
}

#[tokio::test]
async fn only_work_for_a_member_that_has_a_task_follows_on_and_only_until_a_turn_took_it_up() {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let _mail = fixture.hub.open_mail();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    let code = code_of(&fixture, member);
    let hub = &fixture.hub;

    let first = notices.try_recv().unwrap().prompt;
    assert_eq!(carried(hub, member, &first), Some(Carried::NewTask));

    let args = to_member(&code, "And tidy the wording.");
    let more = sent(hub, coordinator, &mut notices, args).await;
    assert_eq!(carried(hub, member, &more), Some(Carried::FollowOn));
    let args = AssignArgs {
        fresh: Some(true),
        ..to_member(&code, "Something else.")
    };
    let fresh = sent(hub, coordinator, &mut notices, args).await;
    assert_eq!(carried(hub, member, &fresh), Some(Carried::NewTask));
    let args = AssignArgs {
        plan_only: true,
        ..to_member(&code, "Plan the relaunch.")
    };
    let reviewed = sent(hub, coordinator, &mut notices, args).await;
    assert_eq!(carried(hub, member, &reviewed), Some(Carried::NewTask));

    // Messages gathered into one turn: a new task among them plans.
    let both = format!("{more}\n\n{fresh}");
    assert_eq!(carried(hub, member, &both), Some(Carried::NewTask));

    // Once a turn took it up, naming it again (a restart's resume) starts
    // nothing over.
    take_up(hub, member, &more);
    assert_eq!(carried(hub, member, &more), Some(Carried::Started));
    take_up(hub, member, &fresh);
    assert_eq!(carried(hub, member, &both), Some(Carried::Started));
    assert_eq!(carried(hub, member, "Carry on."), None);
    assert_eq!(carried(hub, coordinator, &more), None, "not its work");
}
