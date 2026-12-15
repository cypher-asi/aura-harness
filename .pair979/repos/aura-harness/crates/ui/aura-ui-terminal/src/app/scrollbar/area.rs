//! A scrollbar as the last frame drew it, and the thumb's place on its
//! track: where ratatui draws the thumb for a first row, the first row a
//! thumb on a track row stands for, and which cells take hold of it.

use crate::app::PaneTab;
use ratatui::layout::Rect;

/// Most blank columns left of a scrollbar's track that take hold of it
/// too.
pub(crate) const REACH: u16 = 2;

/// What a scrollbar scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollTarget {
    /// The conversation or terminal in the chat panel
    Chat,
    /// A record, process or file shown over the chat panel
    Detail,
    /// The list or document a side panel's tab shows
    Panel(PaneTab),
}

/// A scrollbar as drawn in the last frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollbarArea {
    pub target: ScrollTarget,
    /// The track: one column of the panel's right border
    pub track: Rect,
    /// Rows in the whole list
    pub total: usize,
    /// Rows that fit on screen
    pub visible: usize,
    /// First row on screen
    pub first: usize,
    /// Largest first row the view scrolls to: for a file whose lines wrap
    /// it can be past `total - visible`
    pub last: usize,
    /// Rows of the track, from its top, that nothing was drawn over
    pub open: u16,
    /// Blank columns between the text and the track
    pub margin: u16,
}

impl ScrollbarArea {
    /// The thumb's first row in the track and its length, as ratatui's
    /// `Scrollbar` places it for these positions.
    pub(super) fn thumb(&self) -> (usize, usize) {
        let track = usize::from(self.track.height);
        if track == 0 {
            return (0, 0);
        }
        let total = self.total.max(1);
        let rounded = |rows: usize| (rows.saturating_mul(track) + total / 2) / total;
        let first = self.first.min(self.total.saturating_sub(self.visible));
        // Ratatui keeps the thumb's length fixed and clamps its start so
        // it fits on the track, rather than rounding both ends separately.
        let length = rounded(self.visible).clamp(1, track);
        let start = rounded(first).min(track - length);
        (start, length)
    }

    /// The thumb's first row in the track with the end of the list on
    /// screen: as low as it goes.
    pub(super) fn lowest_top(&self) -> usize {
        Self {
            first: self.last,
            ..*self
        }
        .thumb()
        .0
    }

    /// First row to show with the thumb's top on `top` rows down the
    /// track, the inverse of [`Self::thumb`]. At either end of its travel
    /// the thumb shows that end of the list: in a long list a track row
    /// stands for many rows, and mapping the last one back would stop
    /// short of the end.
    pub(super) fn first_at(&self, top: usize) -> usize {
        if top == 0 {
            return 0;
        }
        if top >= self.lowest_top() {
            return self.last;
        }
        let track = usize::from(self.track.height).max(1);
        ((top.saturating_mul(self.total) + track / 2) / track).min(self.last)
    }

    /// Whether a press on the cell at `column`, `row` takes hold of the
    /// scrollbar: on the track or up to [`REACH`] of the blank columns
    /// left of it, on the rows nothing was drawn over. A list drawn over
    /// the bottom of the chat spans the panel, so the rows it covers on
    /// the track are its rows across those columns too.
    pub(super) const fn covers(&self, column: u16, row: u16) -> bool {
        let track = self.track;
        let reach = if self.margin < REACH {
            self.margin
        } else {
            REACH
        };
        column <= track.x
            && track.x - column <= reach
            && row >= track.y
            && row < track.y + self.open
    }
}
