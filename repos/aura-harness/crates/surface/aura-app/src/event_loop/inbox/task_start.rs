//! How the work an assignment brings starts in the software factory
//! ([`crate::event_loop::factory::follow_on`]): as a new task, which
//! plans first, or as work that follows on from what its member did,
//! which builds.
//!
//! `assign` settles which as it files the assignment
//! ([`Owed::follows_on`]): a member's first assignment, a `fresh` one and
//! a plan-only one are new tasks; any other assignment to a member that
//! has a task ([`has_task`]) fixes or tweaks it.
//!
//! # Invariants
//!
//! * An assignment starts its member's work once: after a turn took it
//!   up ([`super::take_up`]) it is [`Carried::Started`], so a prompt that
//!   names it again (a restart's resume, a retry) never sends a member
//!   that builds back to planning.
//! * Work taken back before it started brings nothing.

use super::*;

/// What the assignments a prompt carries bring their member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Carried {
    /// A new task, not started yet: it plans first
    NewTask,
    /// Work that follows on from what the member did, not started yet:
    /// it builds
    FollowOn,
    /// Only work a turn of the member took up already
    Started,
}

/// Whether `agent` has a task that more work can follow on from, under
/// the inbox's lock, `state`: an assignment it still owes, or the last
/// one it reported finished. One that stopped or failed leaves it none,
/// so its next assignment is a new task.
pub(super) fn has_task(state: &State, agent: AgentId) -> bool {
    let owes = |owed: &Owed| owed.kind == InboxKind::Assignment && !owed.withdrawn;
    state.finished.contains_key(&agent)
        || state
            .owed
            .get(&agent)
            .is_some_and(|owed| owed.iter().any(owes))
}

/// What the assignments `agent` owes whose messages `text` carries bring
/// it: a new task if any is one, else work that follows on, else only
/// work already started; `None` when `text` carries no assignment `agent`
/// owes.
pub(crate) fn carried(hub: &AgentHub, agent: AgentId, text: &str) -> Option<Carried> {
    let state = lock(&hub.inbox.state);
    let mut carried = None;
    for owed in state.owed.get(&agent)? {
        let named = owed.kind == InboxKind::Assignment
            && !owed.withdrawn
            && text.contains(&inbox::marker(owed.kind, &owed.id));
        if !named {
            continue;
        }
        match (owed.taken, owed.follows_on) {
            (false, false) => return Some(Carried::NewTask),
            (false, true) => carried = Some(Carried::FollowOn),
            (true, _) => carried = carried.or(Some(Carried::Started)),
        }
    }
    carried
}
