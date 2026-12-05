//! What the mouse selected and holds: the text selection and the pointer
//! dragging it, the panels' scrollbars and their grab, and what waits to
//! be copied.

use ratatui::{buffer::Cell, layout::Position};
use std::time::Instant;

use super::scrollbar::{PanelBar, ScrollbarGrab};
use super::Selection;

/// The mouse selection, the scrollbar grab and the pending copy.
#[derive(Debug, Default)]
pub(crate) struct SelectionState {
    /// Text selected with the mouse
    pub(crate) selection: Option<Selection>,
    /// The wheel gesture in progress, kept to the panel it started in
    /// (`app::wheel_gesture`)
    pub(crate) wheel: Option<super::wheel_gesture::WheelGesture>,
    /// Where the pointer is while the left button is still held for
    /// `selection`
    pub(crate) selecting: Option<Position>,
    /// A panel's scrollbar while the left button holds it
    pub(crate) scrollbar_grab: Option<ScrollbarGrab>,
    /// The cells of the chat panel's scrollbar track as it was drawn this
    /// frame, to tell what was drawn over it after
    pub(crate) scrollbar_cells: Vec<Cell>,
    /// The other panels' scrollbars drawn this frame
    pub(crate) panel_scrollbars: Vec<PanelBar>,
    /// How many times a drag moved one of `panel_scrollbars`
    pub(crate) scrollbar_moves: u64,
    /// What `selection`'s scroll view belongs to, a panel or a docked
    /// list, whose rows scroll under it (see `drag_scroll`)
    pub(crate) scroll_view: Option<super::dock_scroll::ViewOwner>,
    /// Where the docked lists drew their entries last frame
    pub(crate) dock_views: super::dock_scroll::DockViews,
    /// When the view last scrolled for a selection dragged past its edge
    pub(crate) selection_scrolled: Option<Instant>,
    /// The last step the view scrolled the selection, up or down, and the
    /// row it showed first before; the next frame tells whether it moved
    pub(crate) scroll_step: Option<(bool, usize)>,
    /// The way the view could not scroll on the last step: it is at its
    /// end that way, or its rows fit
    pub(crate) scroll_stuck: Option<bool>,
    /// Whether the selection should be copied after the next frame.
    /// Dropping the selection drops this, not `copy_pending_text`.
    pub(crate) copy_requested: bool,
    /// Text to copy after the next frame instead of the selection
    pub(crate) copy_pending_text: Option<String>,
    /// What that text is, for the notice once it is copied
    pub(crate) copy_label: Option<String>,
    /// The copy buttons drawn this frame and the last one pressed
    pub(crate) copy_buttons: super::copy_buttons::CopyButtons,
    /// Whether `selection` is in the rows docked under the chat (the
    /// to-do drawer, the queue, the status line), which draw it themselves
    pub(crate) docked: bool,
    /// What the press that started a selection, in the docked rows or a
    /// side or Record panel's row, does if it is let go without a drag
    pub(crate) held_click: Option<super::dock_selection::HeldClick>,
}

impl SelectionState {
    /// Drop the selection, the pointer holding it, its scroll timer and its
    /// copy request; text asked for outright stays to be copied.
    pub(crate) fn clear(&mut self) {
        self.selection = None;
        self.selecting = None;
        self.selection_scrolled = None;
        self.scroll_step = None;
        self.scroll_stuck = None;
        self.scroll_view = None;
        self.copy_requested = false;
        self.docked = false;
        self.held_click = None;
    }
}
