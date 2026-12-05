//! The assignment each member works on, for its card in MEMBERS: the one
//! a turn took up, else its oldest one, never one taken back.

use super::super::withdraw::withdraw;
use super::super::*;
use super::support::{code_of, new_channel, start, take_all, to_member};
use crate::event_loop::channels::create_channel;
use crate::event_loop::subagents::tests::fixture;

#[tokio::test]
async fn a_member_works_on_the_assignment_it_took_up_else_its_oldest() {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    let hub = &fixture.hub;
    let tasks = hub.inbox.assigned_tasks();
    assert_eq!(
        tasks.get(&member),
        Some(&("Kick-off".to_string(), "Get to know the code.".to_string()))
    );
    assert!(
        !tasks.contains_key(&coordinator),
        "the coordinator owes none"
    );

    let code = code_of(&fixture, member);
    let footer = AssignArgs {
        subject: "Footer".to_string(),
        ..to_member(&code, "Fix the footer's links.")
    };
    assign(hub, coordinator, footer).await.unwrap();
    let sent = take_all(&mut notices);
    let to_footer = sent.last().unwrap();
    assert_eq!(
        hub.inbox.assigned_tasks()[&member].0,
        "Kick-off",
        "the oldest until a turn takes one up"
    );
    take_up(hub, member, &to_footer.prompt);
    assert_eq!(
        hub.inbox.assigned_tasks()[&member],
        ("Footer".to_string(), "Fix the footer's links.".to_string())
    );

    withdraw(hub, coordinator, member);
    let left = hub.inbox.assigned_tasks();
    assert_eq!(
        left.get(&member).map(|(title, _)| title.as_str()),
        Some("Footer"),
        "a started one still runs and reports"
    );
}

#[tokio::test]
async fn a_withdrawn_assignment_is_no_task_and_a_long_brief_is_cut() {
    let mut fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    let hub = &fixture.hub;
    withdraw(hub, coordinator, member);
    assert!(hub.inbox.assigned_tasks().is_empty(), "taken back");

    let code = code_of(&fixture, member);
    let long = "word ".repeat(400);
    assign(hub, coordinator, to_member(&code, &long))
        .await
        .unwrap();
    let (_, brief) = hub.inbox.assigned_tasks().remove(&member).unwrap();
    assert_eq!(brief.chars().count(), 600);
    assert!(brief.ends_with('…'), "{brief}");
}
