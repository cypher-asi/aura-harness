//! Where the panel drew its entries, as a docked list's scroll view
//! (`app::dock_scroll`): every entry takes [`ITEM_ROWS`] rows of the whole
//! queue, so the entries drawn are a window of its rows.

use super::ITEM_ROWS;
use crate::app::queue_panel::QueueRowArea;
use crate::app::DockView;
use ratatui::layout::Rect;

/// The view of the entries drawn in `rows`, the first of them entry
/// `first` of the queue; `None` when none were drawn.
pub(super) fn dock_view(rows: &[QueueRowArea], first: usize) -> Option<DockView> {
    let top = rows.first()?.row;
    let bottom = rows.last()?.row.bottom();
    let starts = rows
        .iter()
        .enumerate()
        .map(|(at, area)| (area.row.y, (first + at) * ITEM_ROWS))
        .collect();
    let rows = Rect {
        height: bottom.saturating_sub(top.y),
        ..top
    };
    Some(DockView { rows, starts })
}
