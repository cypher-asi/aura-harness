//! Where the drawer drew its entries that scroll, as a docked list's
//! scroll view (`app::dock_scroll`): the screen row each entry starts on
//! and its first row in the whole list, its entries' rows before it.

use super::rows::Entry;
use crate::app::DockView;
use ratatui::layout::Rect;

/// The view of `entries` drawn in `rows` (`None` when they all fit), each
/// of `placed` an entry's index and the screen row it starts on, their
/// text `columns` wide.
pub(super) fn dock_view(
    entries: &[Entry<'_>],
    placed: &[(u16, usize)],
    columns: usize,
    rows: Option<Rect>,
) -> Option<DockView> {
    let rows = rows?;
    let last = placed.iter().map(|&(_, at)| at).max()?;
    let mut firsts = Vec::with_capacity(last + 1);
    let mut first = 0;
    for entry in entries.iter().take(last + 1) {
        firsts.push(first);
        first += entry.rows(columns);
    }
    let starts = placed
        .iter()
        .filter_map(|&(y, at)| Some((y, *firsts.get(at)?)))
        .collect();
    Some(DockView { rows, starts })
}
