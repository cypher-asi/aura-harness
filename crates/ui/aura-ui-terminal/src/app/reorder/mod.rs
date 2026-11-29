//! Dragging a list's items into a new order, shared by every list that
//! reorders (PROJECTS' projects and agents, CHANNELS; WORKFLOWS later).
//!
//! The pieces every list has in common live here; each list keeps only
//! what is its own: which rows are handles, what a block of rows is, how
//! a move under the pointer is made and where the order is saved.
//!
//! - **Press and threshold:** [`ReorderPress`] holds the pressed item by
//!   its key, the row it went down on and the pointer's. It is a press
//!   until the pointer leaves that row, then a drag ([`ReorderPress::step`]).
//!   A press let go on its row is the list's click.
//! - **Drop edge:** [`drop_edge`] says where the dragged rows go, for the
//!   renderer's line: below a target below them, above one above, and,
//!   once they landed, the edge between them and the block they passed.
//!   The swap itself happens only when the pointer lands on the dragged
//!   rows' new place, so a tall block and a short one never swap back and
//!   forth under a still pointer; each list checks that after its move.
//! - **Cancel:** the press keeps the order the drag started from
//!   ([`ReorderPress::before`]); Esc puts it back with [`order_by`] and
//!   nothing is saved.
//! - **Edge auto-scroll:** while a drag is held past a list's top or
//!   bottom, every `SELECTION_SCROLL_EVERY` the list scrolls
//!   [`edge_step`] rows and the move under the pointer is made again (see
//!   `app.rs`).
//!
//! Invariants: an item moves with the rows that belong to it; a drag
//! never changes what is open or selected, only where it is listed; the
//! order is saved once, on release.

use ratatui::layout::Rect;
use std::ops::Range;

mod app;
#[cfg(test)]
mod tests;

/// Most rows a held reorder drag scrolls the list in one step; a text
/// selection passes its own, larger cap to [`edge_step`].
pub(crate) const EDGE_SCROLL_MOST: u16 = 3;

/// The left button is down on a list item that can be dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReorderPress<K> {
    /// The item pressed, by the list's own key
    pub(crate) key: K,
    /// Screen row it went down on
    pub(crate) row: u16,
    /// Screen row the pointer is on now
    pub(crate) pointer: u16,
    /// The pointer has left that row: a drag, no longer a click
    pub(crate) moved: bool,
    /// Which way the pressed rows last moved: `Some(true)` down past the
    /// block below them, `Some(false)` up; `None` before any move
    pub(crate) swapped_down: Option<bool>,
    /// The list's order when the press began, by id, for Esc
    pub(crate) before: Vec<String>,
}

impl<K> ReorderPress<K> {
    /// A press on `key` at screen `row`, the list ordered `before`.
    pub(crate) const fn new(key: K, row: u16, before: Vec<String>) -> Self {
        Self {
            key,
            row,
            pointer: row,
            moved: false,
            swapped_down: None,
            before,
        }
    }

    /// The pointer moved to screen `row`. Returns whether the press is a
    /// drag now: it became one once the pointer left its row, and stays
    /// one if it comes back.
    pub(crate) fn step(&mut self, row: u16) -> bool {
        self.moved |= row != self.row;
        self.pointer = row;
        self.moved
    }

    /// Note that the pressed rows moved, down or up.
    pub(crate) fn swapped(&mut self, down: Option<bool>) {
        if down.is_some() {
            self.swapped_down = down;
        }
    }
}

/// Where a drag stands, for drawing it: list rows, as indexes into the
/// list's rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReorderHit {
    /// Rows of the item being dragged
    pub(crate) dragged: Range<usize>,
    /// Rows of the block the pointer is over, the one the dragged rows
    /// take the place of; the dragged rows themselves once they landed
    /// there. `None` over nothing they may move to.
    pub(crate) target: Option<Range<usize>>,
    /// Where the dragged rows go, as the edge just above this list row
    /// (see [`drop_edge`]). `None` with no target, or before they moved.
    pub(crate) edge: Option<usize>,
}

impl ReorderHit {
    /// The hit of `dragged` rows over `target`, after moving
    /// `swapped_down`.
    pub(crate) fn new(
        dragged: Range<usize>,
        target: Option<Range<usize>>,
        swapped_down: Option<bool>,
    ) -> Self {
        let edge = drop_edge(swapped_down, &dragged, target.as_ref());
        Self {
            dragged,
            target,
            edge,
        }
    }
}

/// The edge the dragged rows go to: below a target below them, above one
/// above; once they landed, the edge between them and the block they
/// passed, by which way they last moved.
pub(crate) fn drop_edge(
    swapped_down: Option<bool>,
    dragged: &Range<usize>,
    target: Option<&Range<usize>>,
) -> Option<usize> {
    target.and_then(|target| match target.start.cmp(&dragged.start) {
        std::cmp::Ordering::Greater => Some(target.end),
        std::cmp::Ordering::Less => Some(target.start),
        std::cmp::Ordering::Equal => {
            swapped_down.map(|down| if down { dragged.start } else { dragged.end })
        }
    })
}

/// How many rows a drag held at screen row `pointer` scrolls the list
/// drawn in `view`: one per row it is past the top (negative) or the
/// bottom, up to `most` rows; none inside. Reordering passes
/// [`EDGE_SCROLL_MOST`]; a text selection, which must cross a long chat
/// fast, passes its own cap.
pub(crate) fn edge_step(view: Rect, pointer: u16, most: u16) -> isize {
    let past = if pointer < view.y {
        view.y - pointer
    } else if pointer >= view.bottom() {
        pointer - view.bottom() + 1
    } else {
        return 0;
    };
    let rows = isize::from(i16::try_from(past.min(most)).unwrap_or(i16::MAX));
    if pointer < view.y {
        -rows
    } else {
        rows
    }
}

/// Put `items` in the order of `order`, by `id`: listed ids first, in
/// that order, then the rest as they were. A channel the order has never
/// seen goes last; an id the list no longer has is skipped.
pub(crate) fn order_by<T>(items: &mut [T], order: &[String], id: impl Fn(&T) -> &str) {
    let place = |item: &T| {
        order
            .iter()
            .position(|known| known == id(item))
            .unwrap_or(usize::MAX)
    };
    items.sort_by_key(|item| place(item));
}
