//! Work for a member that did some carries its conversation on, as it
//! fixes or tweaks its task; the coordinator's `fresh` starts it over.

use super::super::*;
use super::support::{code_of, new_channel, start, to_member};
use crate::event_loop::channels::create_channel;
use crate::event_loop::subagents::tests::fixture;

/// A channel with a member that did `first`, and the coordinator; the
/// assignments it owes are taken up so far as they are (the turn on them
/// began).
async fn member_after(first: &str) -> Member {
    let mut fixture = fixture("unused");
    let notices = fixture.hub.take_notices();
    let mail = fixture.hub.open_mail();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let coordinator = channel.coordinator;
    let member = start(&mut fixture, coordinator, "reviewer").await;
    let code = code_of(&fixture, member);
    let args = AssignArgs {
        subject: first.to_string(),
        ..to_member(&code, "Do the first thing.")
    };
    assign(&fixture.hub, coordinator, args)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    Member {
        fixture,
        coordinator,
        member,
        _notices: notices,
        _mail: mail,
    }
}

/// A channel's coordinator and a member of it that did some work.
struct Member {
    fixture: crate::event_loop::subagents::tests::Fixture,
    coordinator: AgentId,
    member: AgentId,
    /// Kept so the notices sent to the member have somewhere to go
    _notices: tokio::sync::mpsc::UnboundedReceiver<crate::event_loop::notices::Notice>,
    /// Kept so the INBOX tab's mail has somewhere to go
    _mail: tokio::sync::mpsc::UnboundedReceiver<crate::event_loop::mail::MailItem>,
}

/// Assign `subject` to `member`, with `fresh` as the coordinator says;
/// whether the turn on it starts fresh.
async fn assign_again(
    fixture: &crate::event_loop::subagents::tests::Fixture,
    coordinator: AgentId,
    member: AgentId,
    subject: &str,
    fresh: Option<bool>,
) -> bool {
    let code = code_of(fixture, member);
    let args = AssignArgs {
        subject: subject.to_string(),
        fresh,
        ..to_member(&code, "More work.")
    };
    assign(&fixture.hub, coordinator, args)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let owed = lock(&fixture.hub.inbox.state);
    owed.owed
        .get(&member)
        .and_then(|owed| owed.last())
        .is_some_and(|owed| owed.fresh)
}

#[tokio::test]
async fn a_new_members_first_task_is_never_fresh() {
    let Member {
        fixture,
        member,
        coordinator: _,
        _notices: _keep_notices,
        _mail: _keep_mail,
    } = member_after("Review the footer").await;
    let owed = lock(&fixture.hub.inbox.state);
    let first = owed.owed.get(&member).and_then(|owed| owed.first());
    assert!(
        first.is_some_and(|owed| !owed.fresh),
        "nothing to start over"
    );
}

#[tokio::test]
async fn a_fix_or_tweak_carries_the_conversation_on() {
    let Member {
        fixture,
        coordinator,
        member,
        _notices: _keep_notices,
        _mail: _keep_mail,
    } = member_after("Review the footer").await;
    assert!(
        !assign_again(&fixture, coordinator, member, "review the footer", None).await,
        "the same subject is a follow-up"
    );
    assert!(
        !assign_again(&fixture, coordinator, member, "Fix the footer links", None).await,
        "a fix under another subject builds on what it did"
    );
}

#[tokio::test]
async fn the_coordinators_fresh_decides_over_the_default() {
    let Member {
        fixture,
        coordinator,
        member,
        _notices: _keep_notices,
        _mail: _keep_mail,
    } = member_after("Review the footer").await;
    assert!(
        assign_again(
            &fixture,
            coordinator,
            member,
            "Review the footer",
            Some(true)
        )
        .await,
        "fresh on the same subject"
    );
    assert!(
        !assign_again(
            &fixture,
            coordinator,
            member,
            "Build the login page",
            Some(false)
        )
        .await,
        "carried on for other work"
    );
}

#[tokio::test]
async fn taking_up_a_fresh_assignment_says_so_once() {
    let Member {
        fixture,
        coordinator,
        member,
        _notices: _keep_notices,
        _mail: _keep_mail,
    } = member_after("Review the footer").await;
    assert!(
        assign_again(
            &fixture,
            coordinator,
            member,
            "Build the login page",
            Some(true)
        )
        .await
    );
    let prompt = {
        let state = lock(&fixture.hub.inbox.state);
        let owed = state
            .owed
            .get(&member)
            .and_then(|owed| owed.last())
            .cloned();
        let owed = owed.unwrap_or_else(|| panic!("owed"));
        format!("… {} …", aura_ui::inbox::marker(owed.kind, &owed.id))
    };
    assert!(
        take_up(&fixture.hub, member, &prompt),
        "the turn starts fresh"
    );
    assert!(!take_up(&fixture.hub, member, &prompt), "once: it is taken");
}
