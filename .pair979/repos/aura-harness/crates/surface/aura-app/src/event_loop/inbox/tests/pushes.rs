//! A finished assignment's report says what its member pushed, and says
//! so only when that can be read: otherwise the report proves nothing.

use super::super::answers::answer_seen;
use super::super::*;
use super::support::{code_of, new_channel, start, take_all};
use crate::event_loop::channels::create_channel;
use crate::event_loop::subagents::tests::fixture;
use aura_exec_tools::todo::task_reports;

/// What `member`'s report for todo 4 says it pushed, after `work` ran on
/// the assignment's prompt and the hub.
async fn reported_pushes(
    work: impl FnOnce(&AgentHub, AgentId, &str) -> Vec<Message>,
) -> Option<Vec<String>> {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    take_all(&mut notices);
    let args = AssignArgs {
        attachments: None,
        to: Some(code_of(&fixture, member)),
        agent: None,
        subject: "Footer".to_string(),
        prompt: "Fix the footer links.".to_string(),
        todo_id: Some("4".to_string()),
        withdraw: false,
        fresh: None,
        placement: None,
        delivery: None,
        plan_only: false,
    };
    assign(&fixture.hub, coordinator, args).await.unwrap();
    let [assigned] = take_all(&mut notices).try_into().unwrap();
    let messages = work(&fixture.hub, member, &assigned.prompt);
    answer_seen(&fixture.hub, member, &messages);
    let [report] = take_all(&mut notices).try_into().unwrap();
    let [line] = task_reports(&report.prompt).try_into().unwrap();
    assert!(line.ok, "{}", report.prompt);
    line.pushed
}

fn seen(prompt: &str) -> Vec<Message> {
    vec![Message::user(prompt), Message::assistant("Fixed.")]
}

#[tokio::test]
async fn a_report_whose_member_pushed_nothing_says_so() {
    let pushed = reported_pushes(|_, _, prompt| seen(prompt)).await;
    assert_eq!(pushed, Some(Vec::new()));
}

#[tokio::test]
async fn a_report_names_the_branches_its_member_pushed() {
    let pushed = reported_pushes(|hub, member, prompt| {
        note_push_now(hub, member, "aura/footer-rev1");
        seen(prompt)
    })
    .await;
    assert_eq!(pushed, Some(vec!["aura/footer-rev1".to_string()]));
}

#[tokio::test]
async fn a_report_whose_assignment_was_summarised_away_cannot_say_what_was_pushed() {
    let pushed = reported_pushes(|hub, member, prompt| {
        take_up(hub, member, prompt);
        vec![
            Message::user("Summary of the conversation so far."),
            Message::assistant("Fixed."),
        ]
    })
    .await;
    assert_eq!(pushed, None, "unread, so the report proves nothing");
}
