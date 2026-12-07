//! The assignment each member works on, for its card in MEMBERS: the one
//! a turn took up, else its oldest one, never one taken back.

use super::super::answers::{answer_seen, give_up_seen};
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

#[tokio::test]
async fn a_reported_assignment_stays_the_members_task_done_until_one_stops() {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    let [kickoff] = take_all(&mut notices).try_into().unwrap();
    let hub = &fixture.hub;
    assert!(
        hub.inbox.finished_tasks().is_empty(),
        "nothing reported yet"
    );

    let said = vec![
        Message::user(kickoff.prompt.as_str()),
        Message::assistant("Read it all."),
    ];
    answer_seen(hub, member, &said);
    take_all(&mut notices);
    let kicked_off = ("Kick-off".to_string(), "Get to know the code.".to_string());
    assert!(hub.inbox.assigned_tasks().is_empty(), "owes nothing");
    assert_eq!(hub.inbox.finished_tasks().get(&member), Some(&kicked_off));

    let code = code_of(&fixture, member);
    let footer = AssignArgs {
        subject: "Footer".to_string(),
        ..to_member(&code, "Fix the footer's links.")
    };
    assign(hub, coordinator, footer).await.unwrap();
    take_all(&mut notices);
    assert_eq!(hub.inbox.assigned_tasks()[&member].0, "Footer");
    assert_eq!(
        hub.inbox.finished_tasks().get(&member),
        Some(&kicked_off),
        "kept under the new work, which shows first"
    );

    give_up_seen(hub, member, None, "cancelled");
    assert!(hub.inbox.assigned_tasks().is_empty());
    assert!(
        hub.inbox.finished_tasks().is_empty(),
        "a stopped one leaves no task done"
    );
    let coordinator_reports = take_all(&mut notices);
    assert_eq!(coordinator_reports.len(), 1, "{coordinator_reports:?}");
}

#[tokio::test]
async fn a_push_delivers_the_todo_of_the_work_its_member_took_up() {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    let hub = &fixture.hub;
    assert!(
        hub.inbox.linked_todos(member).is_empty(),
        "the kick-off is for no todo"
    );
    let code = code_of(&fixture, member);
    for (subject, todo) in [("Footer", "t1"), ("Header", "t2")] {
        let args = AssignArgs {
            subject: subject.to_string(),
            todo_id: Some(todo.to_string()),
            ..to_member(&code, "Fix the links.")
        };
        assign(hub, coordinator, args).await.unwrap();
    }
    let sent = take_all(&mut notices);
    let footer = (coordinator, "t1".to_string(), "Footer".to_string());
    assert_eq!(
        hub.inbox.linked_todos(member),
        [footer],
        "the oldest until a turn takes one up"
    );
    let header = sent
        .iter()
        .find(|sent| sent.prompt.contains("Header"))
        .unwrap();
    take_up(hub, member, &header.prompt);
    assert_eq!(
        hub.inbox.linked_todos(member),
        [(coordinator, "t2".to_string(), "Header".to_string())]
    );
}
