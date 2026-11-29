//! The Kernel panel's MEMORY tab: the memories of the agent on screen,
//! folded from the memory transactions in its record, and the history of
//! the one opened.
//!
//! The tab keeps every memory transaction it was sent for the agent and
//! folds them with the same [`MemoryBook`] the store's index uses, so it
//! shows what the kernel holds. Opening a memory (Enter or a click) lists
//! the transactions about it; Esc goes back to the list.

use crate::app::panel_areas::contains;
use crate::app::wheel_views::WheelList;
use crate::app::{App, HoverTarget};
use aura_core_types::memory::{Memory, MemoryBook, MemoryPayload};
use aura_core_types::MemoryId;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

#[cfg(test)]
mod tests;

/// Rows each memory takes in the list: its text, then who changed it when.
pub const MEMORY_ROWS: usize = 2;

/// Most transactions the tab keeps for one agent, oldest dropped first.
const MAX_TXS: usize = 10_000;

/// Rows a page key moves.
const PAGE: isize = 10;

/// An open memory: its id, what it is now (`None` once removed) and the
/// transactions about it, oldest first.
pub type OpenMemory<'a> = (MemoryId, Option<&'a Memory>, Vec<&'a (u64, MemoryPayload)>);

/// The MEMORY tab's state.
#[derive(Debug, Default)]
pub(crate) struct MemoryTab {
    /// The agent whose memories these are (hex)
    agent: String,
    /// Its memory transactions, by sequence, oldest first
    txs: Vec<(u64, MemoryPayload)>,
    /// Their fold
    book: MemoryBook,
    /// The memories as listed, newest-changed first
    listed: Vec<Memory>,
    /// Highlighted item of the list
    pub(crate) selected: usize,
    /// First item on screen
    pub(crate) scroll: usize,
    /// The memory whose history is open
    open: Option<MemoryId>,
    /// First history row on screen
    pub(crate) history_scroll: usize,
    /// Where the list's rows were drawn last frame
    pub(crate) rows_area: Option<Rect>,
}

impl MemoryTab {
    /// Fold `txs` from the start, then list the memories.
    fn refold(&mut self) {
        let mut book = MemoryBook::default();
        for (seq, payload) in &self.txs {
            book.apply(*seq, payload);
        }
        self.book = book;
        self.relist();
    }

    fn relist(&mut self) {
        let mut listed: Vec<Memory> = self.book.memories.values().cloned().collect();
        listed.sort_by_key(|memory| std::cmp::Reverse(memory.changed_seq));
        self.listed = listed;
        self.selected = self.selected.min(self.listed.len().saturating_sub(1));
    }

    /// The transactions about memory `id`, oldest first.
    fn history_of(&self, id: MemoryId) -> Vec<&(u64, MemoryPayload)> {
        self.txs
            .iter()
            .filter(|(_, payload)| payload.change.ids().contains(&id))
            .collect()
    }
}

impl App {
    /// Take agent `agent_id`'s memory transactions, replacing what the tab
    /// held.
    pub(super) fn set_memories(&mut self, agent_id: String, mut txs: Vec<(u64, MemoryPayload)>) {
        let tab = &mut self.memory;
        if tab.agent != agent_id {
            *tab = MemoryTab::default();
            tab.agent = agent_id;
        }
        let excess = txs.len().saturating_sub(MAX_TXS);
        txs.drain(..excess);
        tab.txs = txs;
        tab.refold();
    }

    /// Take a memory transaction appended to agent `agent_id`'s record:
    /// only that of the agent the tab shows.
    pub(super) fn add_memory_tx(&mut self, agent_id: &str, seq: u64, payload: MemoryPayload) {
        let tab = &mut self.memory;
        if tab.agent != agent_id || tab.txs.iter().any(|(at, _)| *at == seq) {
            return;
        }
        tab.book.apply(seq, &payload);
        tab.txs.push((seq, payload));
        if tab.txs.len() > MAX_TXS {
            tab.txs.remove(0);
        }
        tab.relist();
    }

    /// The memories the MEMORY tab lists, newest-changed first.
    #[must_use]
    pub fn memories(&self) -> &[Memory] {
        &self.memory.listed
    }

    /// The highlighted memory of the list.
    #[must_use]
    pub const fn selected_memory(&self) -> usize {
        self.memory.selected
    }

    /// The memory whose history is open, with its transactions (oldest
    /// first): the memory as it is now, or `None` once removed.
    #[must_use]
    pub fn open_memory(&self) -> Option<OpenMemory<'_>> {
        let id = self.memory.open?;
        Some((
            id,
            self.memory.book.memories.get(&id),
            self.memory.history_of(id),
        ))
    }

    /// Keep the highlighted memory inside a list showing `visible`
    /// memories; returns the first to show.
    pub fn sync_memory_scroll(&mut self, visible: usize) -> usize {
        let tab = &mut self.memory;
        let at = (tab.scroll, tab.selected);
        tab.scroll = self
            .panels
            .wheel
            .place(WheelList::Memory, at, (visible, tab.listed.len()));
        tab.scroll
    }

    /// Keep the history's first row inside its `total` rows, `visible`
    /// of them fitting; returns it.
    pub fn sync_memory_history_scroll(&mut self, visible: usize, total: usize) -> usize {
        let tab = &mut self.memory;
        tab.history_scroll = tab.history_scroll.min(total.saturating_sub(visible));
        tab.history_scroll
    }

    /// Record where the MEMORY list was drawn this frame (`None` while a
    /// history or nothing is shown).
    pub fn set_memory_rows(&mut self, area: Option<Rect>) {
        self.memory.rows_area = area;
    }

    /// The MEMORY list's rows as drawn last frame and the row of the list
    /// on its top row.
    pub(in crate::app) const fn memory_view(&self) -> (Option<Rect>, usize) {
        (self.memory.rows_area, self.memory.scroll * MEMORY_ROWS)
    }

    /// The memory drawn at a screen cell, on either of its rows.
    pub(in crate::app) fn memory_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .memory
            .rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.memory.scroll + usize::from(row - rows.y) / MEMORY_ROWS;
        (index < self.memory.listed.len()).then_some(index)
    }

    /// What the pointer is over in the MEMORY list.
    pub(in crate::app) fn memory_hover_at(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.memory_row_at(column, row).map(HoverTarget::MemoryRow)
    }

    /// The wheel scrolls the list `delta` items, or the open history
    /// `delta` rows, leaving the highlight where it is.
    pub(in crate::app) fn wheel_memory(&mut self, delta: isize) {
        if self.memory.open.is_some() {
            let tab = &mut self.memory;
            tab.history_scroll = tab.history_scroll.saturating_add_signed(delta);
            return;
        }
        let scroll = self.memory.scroll;
        self.memory.scroll = self.wheel_list(WheelList::Memory, scroll, delta.signum());
    }

    /// Highlight memory `index` (kept inside the list when drawn).
    fn select_memory(&mut self, index: usize) {
        self.panels.wheel.release(WheelList::Memory);
        let last = self.memory.listed.len().saturating_sub(1);
        self.memory.selected = index.min(last);
    }

    fn move_memory(&mut self, delta: isize) {
        let at = self.memory.selected.saturating_add_signed(delta);
        self.select_memory(at);
    }

    /// Open the history of memory `index` of the list.
    fn open_memory_at(&mut self, index: usize) {
        if let Some(memory) = self.memory.listed.get(index) {
            self.memory.open = Some(memory.id);
            self.memory.history_scroll = 0;
        }
    }

    /// A click on the list highlights the memory there and opens it.
    pub(in crate::app) fn click_memory(&mut self, column: u16, row: u16) {
        if let Some(index) = self.memory_row_at(column, row) {
            self.select_memory(index);
            self.open_memory_at(index);
        }
    }

    /// Keys of the MEMORY tab: in the list the arrows, page and end keys
    /// move the highlight and Enter opens it; in a history they scroll it
    /// and Esc goes back.
    pub(in crate::app) fn handle_memory_key(&mut self, key: KeyEvent) {
        if self.memory.open.is_some() {
            let tab = &mut self.memory;
            match key.code {
                KeyCode::Esc | KeyCode::Backspace => tab.open = None,
                KeyCode::Up => tab.history_scroll = tab.history_scroll.saturating_sub(1),
                KeyCode::Down => tab.history_scroll += 1,
                KeyCode::Home => tab.history_scroll = 0,
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Up => self.move_memory(-1),
            KeyCode::Down => self.move_memory(1),
            KeyCode::PageUp => self.move_memory(-PAGE),
            KeyCode::PageDown => self.move_memory(PAGE),
            KeyCode::Home => self.select_memory(0),
            KeyCode::End => self.select_memory(usize::MAX),
            KeyCode::Enter => self.open_memory_at(self.memory.selected),
            _ => {}
        }
    }
}
