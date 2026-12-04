//! Which entries the drawer's default view picks when they don't all
//! fit: those that matter most first, then shown in list order.
//!
//! The order they claim the room in:
//! 1. the anchor: the first item in progress, else the first item waiting
//!    on the user, else the first entry; it shows even cut short;
//! 2. the "Finished to-dos" row, when it fits beside the anchor;
//! 3. the items waiting on the user ([`TodoView::waits_on_user`]), in
//!    list order, so a row only the user can move is never the one left
//!    out to make room for one that moves on its own;
//! 4. everything else (pending items and open merges): after the anchor
//!    going down, then before it going up.
//!
//! Each is taken when it fits in the room still left and skipped
//! otherwise. Without items waiting on the user, this is the window that
//! starts at the item in progress and fills down, then up.
//!
//! [`TodoView::waits_on_user`]: crate::events::TodoView::waits_on_user

use super::fit::Measure;
use super::Entry;
use crate::app::merge_is_open;
use crate::events::TodoState;

impl Entry<'_> {
    /// Whether the header's `N active` counts the entry: an item still
    /// open, or a merge that waits or runs.
    pub(in crate::renderer::todo_drawer) fn is_active(self) -> bool {
        match self {
            Self::Open(_) => true,
            Self::Merge(entry) => merge_is_open(entry),
            Self::History { .. } | Self::Closed(_) => false,
        }
    }

    /// Whether the entry is an item only the user can move on.
    fn waits_on_user(self) -> bool {
        matches!(self, Self::Open(todo) if todo.waits_on_user())
    }
}

/// The entries of `entries` the default view shows in `room` units, in
/// list order: at least the anchor.
pub(super) fn pick(entries: &[Entry<'_>], (room, measure): (usize, Measure)) -> Vec<usize> {
    if entries.is_empty() {
        return Vec::new();
    }
    let anchor = anchor(entries);
    let units = |at: usize| entries.get(at).map_or(0, |entry| entry.units(measure));
    let mut shown = vec![anchor];
    let mut used = units(anchor);
    for at in ranked(entries, anchor) {
        let needs = units(at);
        if used + needs <= room {
            shown.push(at);
            used += needs;
        }
    }
    shown.sort_unstable();
    shown
}

/// The entry that always shows: the first item in progress, else the
/// first waiting on the user, else the first.
fn anchor(entries: &[Entry<'_>]) -> usize {
    entries
        .iter()
        .position(|e| matches!(e, Entry::Open(t) if t.state == TodoState::InProgress))
        .or_else(|| entries.iter().position(|e| e.waits_on_user()))
        .unwrap_or(0)
}

/// Every entry but `anchor`, in the order they claim the room.
fn ranked(entries: &[Entry<'_>], anchor: usize) -> Vec<usize> {
    let is_history = |at: &usize| matches!(entries[*at], Entry::History { .. });
    let waits = |at: &usize| entries[*at].waits_on_user();
    let others = (0..entries.len()).filter(|&at| at != anchor);
    let mut ranked: Vec<usize> = others.clone().filter(is_history).collect();
    ranked.extend(others.filter(waits));
    let rest = (anchor + 1..entries.len()).chain((0..anchor).rev());
    ranked.extend(rest.filter(|at| !is_history(at) && !waits(at)));
    ranked
}

#[cfg(test)]
mod tests;
