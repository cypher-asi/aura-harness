//! Where the chat's blocks fall in its rows, as of the last
//! [`ChatLineCache::update`]: the row a block starts on, the block on a
//! row, and the blocks in order.

use super::{BlockLines, ChatLineCache};

impl ChatLineCache {
    /// Where the block keyed `key` falls as of the last [`Self::update`]:
    /// its first row counted from the chat's first, with `gap` blank rows
    /// above every block, and its rows. `None` when it isn't shown.
    pub(crate) fn row_of(&self, key: u64, gap: usize) -> Option<(usize, usize)> {
        let mut row = 0;
        for at in &self.order {
            let Some(block) = self.entries.get(at) else {
                continue;
            };
            row += gap;
            if *at == key {
                return Some((row, block.lines.len()));
            }
            row += block.lines.len();
        }
        None
    }

    /// The block drawn on row `line`, counted from the chat's first, as
    /// of the last [`Self::update`]: its key, the row within it and its
    /// lines.
    pub(crate) fn block_at(&self, line: usize) -> Option<(u64, usize, &BlockLines)> {
        let gap = self.block_gap();
        let mut row = 0;
        for key in &self.order {
            let Some(block) = self.entries.get(key) else {
                continue;
            };
            row += gap;
            if let Some(within) = line.checked_sub(row).filter(|&at| at < block.lines.len()) {
                return Some((*key, within, block));
            }
            row += block.lines.len();
        }
        None
    }

    /// Blocks in conversation order as of the last [`Self::update`]. The
    /// gap of [`Self::block_gap`] goes above each.
    pub(crate) fn blocks(&self) -> impl Iterator<Item = &BlockLines> {
        self.order.iter().filter_map(|key| self.entries.get(key))
    }
}
