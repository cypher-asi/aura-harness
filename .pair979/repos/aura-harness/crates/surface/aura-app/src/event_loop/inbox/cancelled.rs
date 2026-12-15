//! Work the user cancelled before any of it was built: a `/plan` plan
//! they declined ([`crate::event_loop::factory::review`]). Its coordinator
//! is told, and the todo it was for is cancelled, not done.

use super::answers::{reply, Outcome};
use super::*;

/// What the coordinator is told of a plan the user cancelled.
pub(crate) const CANCELLED_BY_USER: &str =
    "The user cancelled this plan in the channel before anything was built. Nothing was \
     changed, and the member is archived.";

/// Take back everything `member` owes `coordinator`: each assignment is
/// answered as cancelled by the user, closing its todo as cancelled;
/// anything else is dropped, as the coordinator hears of the cancel
/// anyway. Returns how many assignments were answered.
pub(crate) fn tell_cancelled(hub: &AgentHub, member: AgentId, coordinator: AgentId) -> usize {
    let taken: Vec<Owed> = {
        let mut state = lock(&hub.inbox.state);
        let Some(owed) = state.owed.get_mut(&member) else {
            return 0;
        };
        let (taken, kept): (Vec<Owed>, Vec<Owed>) =
            owed.drain(..).partition(|owed| owed.from == coordinator);
        *owed = kept;
        if owed.is_empty() {
            state.owed.remove(&member);
        }
        taken
    };
    let mut told = 0;
    for owed in taken
        .iter()
        .filter(|owed| owed.kind == InboxKind::Assignment && !owed.withdrawn)
    {
        reply(
            hub,
            member,
            owed,
            (Outcome::Cancelled, None),
            CANCELLED_BY_USER,
        );
        told += 1;
    }
    told
}
