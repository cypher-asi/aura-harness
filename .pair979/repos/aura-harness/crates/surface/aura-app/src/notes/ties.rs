//! Which sidekick chats belong to which notes, and which notes the
//! sidekick may edit: the part of the Notes service's state a turn reads
//! as it starts (its tools and its preamble), shared without a trip to
//! the service's thread. The service is its only writer.

use aura_core_notes::NoteRef;
use aura_core_types::AgentId;
use parking_lot::RwLock;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Default)]
struct State {
    chats: HashMap<AgentId, NoteRef>,
    edit_on: HashSet<NoteRef>,
}

/// The shared ties.
#[derive(Debug, Clone, Default)]
pub struct NoteTies(Arc<RwLock<State>>);

impl NoteTies {
    /// The note `agent`'s chat belongs to.
    #[must_use]
    pub fn note_of(&self, agent: AgentId) -> Option<NoteRef> {
        self.0.read().chats.get(&agent).cloned()
    }

    /// Whether `agent` is a sidekick chat whose note it may edit.
    #[must_use]
    pub fn may_edit(&self, agent: AgentId) -> bool {
        let state = self.0.read();
        state
            .chats
            .get(&agent)
            .is_some_and(|note| state.edit_on.contains(note))
    }

    /// The chats of `note`, as agent ids in hex, in no order.
    #[must_use]
    pub fn chats_of(&self, note: &NoteRef) -> Vec<String> {
        let mut chats: Vec<String> = self
            .0
            .read()
            .chats
            .iter()
            .filter(|(_, tied)| *tied == note)
            .map(|(agent, _)| agent.to_hex())
            .collect();
        chats.sort();
        chats
    }

    /// Take the config's ties as they now are.
    pub(super) fn set(&self, chats: &BTreeMap<String, NoteRef>, edit_on: &BTreeSet<NoteRef>) {
        let chats = chats
            .iter()
            .filter_map(|(hex, note)| AgentId::from_hex(hex).ok().map(|id| (id, note.clone())))
            .collect();
        let mut state = self.0.write();
        state.chats = chats;
        state.edit_on = edit_on.iter().cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_may_edit_only_its_own_note_with_the_switch_on() {
        let ties = NoteTies::default();
        let agent = AgentId::new([3; 32]);
        let note = NoteRef::parse("r:a.md").unwrap();
        let chats = BTreeMap::from([(agent.to_hex(), note.clone())]);
        ties.set(&chats, &BTreeSet::new());
        assert_eq!(ties.note_of(agent), Some(note.clone()));
        assert!(!ties.may_edit(agent));
        ties.set(&chats, &BTreeSet::from([note.clone()]));
        assert!(ties.may_edit(agent));
        assert!(!ties.may_edit(AgentId::new([4; 32])));
        assert_eq!(ties.chats_of(&note), [agent.to_hex()]);
    }
}
