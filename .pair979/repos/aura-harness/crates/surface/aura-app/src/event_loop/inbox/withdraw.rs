//! Work a coordinator takes back before it started, by withdrawing it
//! (`assign` with `withdraw`) or by handing its todo to another member.
//!
//! # Invariant
//!
//! An assignment taken back never starts. It stays owed, marked
//! withdrawn, until the member's queue reaches it: the event loop then
//! drops it unrun and forgets it ([`take_withdrawn`]). One already
//! running is not stopped; it still reports as usual, unless its
//! coordinator stopped the turn ([`take_back`]).

use super::*;
use crate::event_loop::coordinator_view::members::{MemberAction, MemberAsk};

/// Mark as withdrawn the assignments `coordinator` gave `member` that
/// are still owed. Returns how many were marked.
pub(crate) fn withdraw(hub: &AgentHub, coordinator: AgentId, member: AgentId) -> usize {
    let mut state = lock(&hub.inbox.state);
    let Some(owed) = state.owed.get_mut(&member) else {
        return 0;
    };
    let mut marked = 0;
    for request in owed.iter_mut().filter(|request| {
        request.kind == InboxKind::Assignment && request.from == coordinator && !request.withdrawn
    }) {
        request.withdrawn = true;
        marked += 1;
    }
    marked
}

/// Take back all `coordinator` asked of `member`, whose turn it stops:
/// what a turn started on is forgotten, so the stopped turn tells it
/// nothing; the rest is marked withdrawn and never starts. Returns how
/// many were taken back.
pub(crate) fn take_back(hub: &AgentHub, coordinator: AgentId, member: AgentId) -> usize {
    let mut state = lock(&hub.inbox.state);
    let Some(owed) = state.owed.get_mut(&member) else {
        return 0;
    };
    let before = owed.len();
    owed.retain(|request| request.from != coordinator || !request.taken);
    let mut taken = before - owed.len();
    for request in owed
        .iter_mut()
        .filter(|request| request.from == coordinator && !request.withdrawn)
    {
        request.withdrawn = true;
        taken += 1;
    }
    if owed.is_empty() {
        state.owed.remove(&member);
    }
    taken
}

/// Mark as withdrawn the assignments `coordinator` gave for its todo
/// `todo` to members other than `keep`, which it now went to. Returns the
/// members they were taken from.
pub(crate) fn withdraw_todo(
    hub: &AgentHub,
    coordinator: AgentId,
    keep: AgentId,
    todo: &str,
) -> Vec<AgentId> {
    let mut state = lock(&hub.inbox.state);
    let mut taken = Vec::new();
    for (member, owed) in state.owed.iter_mut().filter(|(member, _)| **member != keep) {
        let mut took = false;
        for request in owed.iter_mut().filter(|request| {
            request.kind == InboxKind::Assignment
                && request.from == coordinator
                && request.todo.as_deref() == Some(todo)
                && !request.withdrawn
        }) {
            request.withdrawn = true;
            took = true;
        }
        if took {
            taken.push(*member);
        }
    }
    taken
}

/// Whether `text`, work queued for `agent`, is an assignment its
/// coordinator took back: as [`take_withdrawn`], but forgetting nothing.
pub(in crate::event_loop) fn is_withdrawn_work(hub: &AgentHub, agent: AgentId, text: &str) -> bool {
    lock(&hub.inbox.state).owed.get(&agent).is_some_and(|owed| {
        owed.iter().any(|request| {
            request.withdrawn && text.contains(&inbox::marker(request.kind, &request.id))
        })
    })
}

/// Whether `member` owes anyone work that wasn't taken back.
pub(in crate::event_loop) fn owes_live(hub: &AgentHub, member: AgentId) -> bool {
    lock(&hub.inbox.state)
        .owed
        .get(&member)
        .is_some_and(|owed| owed.iter().any(|request| !request.withdrawn))
}

/// What the loop answers a [`MemberAction::CancelStart`] of a member that
/// isn't starting.
pub(in crate::event_loop) const NOT_STARTING: &str = "it isn't starting";

/// Longest the loop may take to cancel a start.
const CANCEL_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Cancel the start of `member`, whose work `coordinator` just took back,
/// when that was all it had: a member still starting for nothing must not
/// go on booting a machine. Returns what the coordinator is told, when
/// the member was starting.
pub(crate) async fn cancel_start_if_idle(
    hub: &AgentHub,
    coordinator: AgentId,
    member: AgentId,
) -> Option<String> {
    let starting = hub.status.is_starting(member)
        || hub.recovery.start_wait(member)
        || lock(&hub.cloud_starts).contains(&member);
    if !starting {
        return None;
    }
    let (reply, answer) = tokio::sync::oneshot::channel();
    let ask = MemberAsk {
        action: MemberAction::CancelStart,
        by: coordinator,
        members: vec![member],
        reason: None,
        reply,
    };
    if !hub.coordinated.members.ask(ask) {
        return None;
    }
    let outcome = match tokio::time::timeout(CANCEL_WAIT, answer).await {
        Ok(Ok(mut outcomes)) => outcomes.pop()?,
        _ => return Some("Its start couldn't be cancelled in time; it may still start.".into()),
    };
    match outcome {
        Ok(said) => Some(said),
        Err(why) if why == NOT_STARTING => None,
        Err(why) => Some(why),
    }
}

/// Give up what `agent`, whose start was cancelled, owes that wasn't
/// taken back, telling the senders `why`, and forget what was taken back
/// of `dropped`, the texts of the work its queue held. Work taken back
/// that hasn't reached its queue yet stays owed, marked, so it is
/// dropped unrun when it arrives instead of starting the member again.
pub(in crate::event_loop) fn give_up_cancelled(
    hub: &AgentHub,
    agent: AgentId,
    dropped: &[String],
    why: &str,
) {
    for text in dropped {
        take_withdrawn(hub, agent, text);
    }
    let live = {
        let mut state = lock(&hub.inbox.state);
        let Some(owed) = state.owed.remove(&agent) else {
            return;
        };
        let (withdrawn, live): (Vec<Owed>, Vec<Owed>) =
            owed.into_iter().partition(|request| request.withdrawn);
        if !withdrawn.is_empty() {
            state.owed.insert(agent, withdrawn);
        }
        live
    };
    super::answers::give_up_owed(hub, agent, &live, why);
}

/// Whether `text`, work about to start for `agent`, is an assignment its
/// coordinator took back. When it is, it is forgotten: the caller drops
/// the work unrun.
pub(in crate::event_loop) fn take_withdrawn(hub: &AgentHub, agent: AgentId, text: &str) -> bool {
    let mut state = lock(&hub.inbox.state);
    let Some(owed) = state.owed.get_mut(&agent) else {
        return false;
    };
    let Some(at) = owed.iter().position(|request| {
        request.withdrawn && text.contains(&inbox::marker(request.kind, &request.id))
    }) else {
        return false;
    };
    let request = owed.remove(at);
    if owed.is_empty() {
        state.owed.remove(&agent);
    }
    info!(
        agent = %agent.to_hex(),
        id = %request.id,
        "Dropped an assignment its coordinator took back before it started"
    );
    true
}
