//! Which live group of steps a step was laid out in, as of the last
//! update: the chat's thinking preview opens and folds a running thought
//! together with its group (`app/running_thought.rs`).

use super::ChatLineCache;

impl ChatLineCache {
    /// The key of the live group of several steps that holds the step
    /// of message `id`, as of the last [`Self::update`]. `None` for a
    /// step laid out alone, a finished group, or one not laid out yet.
    pub(crate) fn live_group_of(&self, id: u64) -> Option<u64> {
        self.blocks_in_order()
            .find(|(_, block)| block.steps.len() > 1 && block.steps.contains_key(&id))
            .map(|(key, _)| key)
    }

    /// The message ids of the steps of the live block keyed `key`, as of
    /// the last [`Self::update`]; empty for a block that keeps none.
    pub(crate) fn steps_in(&self, key: u64) -> Vec<u64> {
        self.entries
            .get(&key)
            .map(|block| block.steps.keys().copied().collect())
            .unwrap_or_default()
    }

    /// The blocks as of the last update, with their keys, newest first:
    /// a live group is at the chat's end.
    fn blocks_in_order(&self) -> impl Iterator<Item = (u64, &super::BlockLines)> {
        (self.order.iter().rev()).filter_map(|key| Some((*key, self.entries.get(key)?)))
    }
}
