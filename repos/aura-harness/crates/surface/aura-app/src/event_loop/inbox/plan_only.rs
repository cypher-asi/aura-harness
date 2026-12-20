//! Plan-only work in `assign`: what `/plan <request>` in a coordinator's
//! chat hands out. Its member plans and stops; the plan waits for the
//! user's review in the channel ([`crate::event_loop::factory::review`]).
//!
//! # Invariants
//!
//! * Work assigned in a coordinator turn that started from the user's
//!   `/plan` is plan-only, whatever the call says: the hub holds to the
//!   user's ask even when the model forgets the flag.
//! * A member is marked plan-only before its letter is sent, so its first
//!   turn already plans for review; the mark goes if the letter isn't sent.
//! * Taking back plan-only work whose plan waits for review cancels the
//!   review: the member is archived and the work's todo cancelled.
//! * A review belongs to the work it was asked for. A new task that is
//!   not plan-only drops the member's earlier one as it is sent; work
//!   that follows on a plan waiting for review revises that plan
//!   ([`crate::event_loop::factory::follow_on`]).

use super::*;
use crate::event_loop::coordinator_view::members::{MemberAction, MemberAsk};
use aura_ui::events::is_plan_request;

/// What a plan-only brief says after the coordinator's words.
pub(super) const PLAN_ONLY_NOTE: &str = "Plan only: research, write the plan with \
     `create_plan` and end your turn. The user reviews it in the channel before anything is \
     built; once they proceed, it is built, with their edits if they made any.";

/// What the coordinator is told of plan-only work it assigned.
pub(super) const PLAN_ONLY_SAID: &str =
    " Plan only: its plan waits for the user's review in your chat, and only the user starts its build.";

/// What the coordinator is told of work that is `plan_only` or not.
pub(super) const fn said_note(plan_only: bool) -> &'static str {
    if plan_only {
        PLAN_ONLY_SAID
    } else {
        ""
    }
}

/// Whether the work `plan_only` asks for, from `caller`, is plan-only: it
/// says so, or `caller`'s turn started from the user's `/plan`.
pub(super) fn is_plan_only(hub: &AgentHub, caller: AgentId, plan_only: bool) -> bool {
    plan_only
        || hub
            .factory_flows
            .prompt_of(caller)
            .is_some_and(|prompt| is_plan_request(&prompt))
}

/// `brief`, with [`PLAN_ONLY_NOTE`] when the work is `plan_only`.
pub(super) fn brief_for(brief: &str, plan_only: bool) -> String {
    if plan_only {
        format!("{brief}\n\n{PLAN_ONLY_NOTE}")
    } else {
        brief.to_string()
    }
}

/// Send `letter` to `peer` from `circle`'s coordinator `caller` (as
/// [`send_letter`]), marking `peer` plan-only first when `plan_only`, and
/// dropping the mark when the letter isn't sent.
pub(super) fn send_assignment(
    hub: &AgentHub,
    circle: &Circle,
    peer: &Peer,
    letter: Letter<'_>,
    plan_only: bool,
) -> Result<messages::Sent, String> {
    let member = peer.agent.agent_id;
    if plan_only {
        let subject = letter
            .subject
            .map_or_else(|| subject_of(letter.text), str::to_string);
        let flows = &hub.factory_flows;
        flows.request_review(member, circle.me.agent_id, &subject);
    }
    let sent = send_letter(hub, circle, peer, letter);
    // A new task that isn't plan-only is built right after its plan: a
    // review left from the member's earlier work no longer holds it.
    let builds_unreviewed = sent.is_ok() && !plan_only && !letter.follows_on;
    if builds_unreviewed || (sent.is_err() && plan_only) {
        hub.factory_flows.drop_review(member);
    }
    sent
}

/// Most time the loop may take to cancel a review.
const CANCEL_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// `assign` `withdraw` of `member`, whose plan-only work from `caller`
/// has a review: cancel it on the loop, which archives the member. `None`
/// when `member` has no review of `caller`'s, so the work is taken back
/// as any other.
pub(super) async fn withdraw_review(
    hub: &AgentHub,
    caller: AgentId,
    member: AgentId,
) -> Option<String> {
    let mark = hub.factory_flows.review_of(member)?;
    if mark.coordinator != caller {
        return None;
    }
    let (reply, answer) = tokio::sync::oneshot::channel();
    let ask = MemberAsk {
        action: MemberAction::CancelReview,
        by: caller,
        members: vec![member],
        reason: None,
        reply,
    };
    if !hub.coordinated.members.ask(ask) {
        return Some("the app is shutting down".to_string());
    }
    let outcome = match tokio::time::timeout(CANCEL_WAIT, answer).await {
        Ok(Ok(mut outcomes)) => outcomes.pop()?,
        _ => return Some("The plan couldn't be cancelled in time; try again.".to_string()),
    };
    Some(match outcome {
        Ok(said) | Err(said) => said,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_only_brief_says_so_after_the_coordinators_words() {
        let brief = brief_for("Add a login form.", true);
        assert!(brief.starts_with("Add a login form.\n\n"), "{brief}");
        assert!(brief.contains("Plan only"), "{brief}");
        assert!(brief.contains("create_plan"), "{brief}");
        assert_eq!(brief_for("Add a login form.", false), "Add a login form.");
    }
}
