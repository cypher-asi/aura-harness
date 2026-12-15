//! Where the queued-messages panel drew its parts in the last frame, and
//! what of it a screen cell is on, for the mouse.

use crate::animation::AURA_WIDTH;
use crate::app::contains;
use crate::components::ROW_INSET;
use ratatui::layout::Rect;

/// A clickable part of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueSpot {
    /// The header row, which folds or opens the panel
    Header,
    /// The header's `+N more`, which expands the panel, or once expanded
    /// shows the entries after those shown
    More,
    /// `Show less`, under an expanded panel's entries: back to the first
    /// view
    Less,
    /// The entry with id `id`, or one of its actions
    Row {
        /// Id of the entry
        id: u64,
        /// Which part of the row
        part: QueuePart,
    },
}

/// A part of an entry's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueuePart {
    /// The text, which a drag selects
    Body,
    /// The icon column, on both rows: the handle a drag moves the entry by
    Handle,
    /// `Send Now →`
    SendNow,
    /// `✎`, on messages only
    Edit,
    /// `✕`
    Remove,
}

/// Where the renderer drew one entry and its actions in the last frame.
/// An action has a rect only when it was drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QueueRowArea {
    /// Id of the entry
    pub(crate) id: u64,
    /// The whole row
    pub(crate) row: Rect,
    /// `Send Now →`
    pub(crate) send_now: Option<Rect>,
    /// `✎`
    pub(crate) edit: Option<Rect>,
    /// `✕`
    pub(crate) remove: Option<Rect>,
}

impl QueueRowArea {
    /// Whether screen cell `column`, `row` is on the entry's drag handle:
    /// its icon column (the inset, the dot and the gap after it).
    pub(super) fn on_handle(&self, column: u16, row: u16) -> bool {
        let handle = ROW_INSET + AURA_WIDTH + 1;
        let width = u16::try_from(handle).unwrap_or(u16::MAX);
        contains(Some(self.row), column, row) && column < self.row.x.saturating_add(width)
    }
}

/// Where the renderer drew the panel in the last frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct QueueAreas {
    /// The header row
    pub(crate) header: Option<Rect>,
    /// The header's `+N more`, while entries are off screen
    pub(crate) more: Option<Rect>,
    /// `Show less`, while the panel is expanded
    pub(crate) less: Option<Rect>,
    /// The entries on screen, top to bottom
    pub(crate) rows: Vec<QueueRowArea>,
}
