//! Where the pointer is over text a drag would select, and whether a
//! drag is selecting text now, for a front end with a pointer of its own
//! (the desktop window) to show the text-select cursor, the I-beam.
//!
//! The terminal cannot set the pointer's shape, so only front ends that
//! can read these. The rule they serve: over text that can be selected
//! the pointer is the I-beam, and it stays the I-beam for the whole drag
//! that selects, wherever the pointer goes, until the button comes up.
//! What a click acts on (a link, a row, a tab, a button) keeps its own
//! cursor, the hand, so the hover target wins over the text it sits on.
//! The I-beam, not the hand, is the text cursor here: the hand already
//! means "a click does something" across the app.
//!
//! Selectable text is what a press starts a selection in: a panel's
//! scroll view or its text area (`App::new_selection`), a one-line
//! field's text, and the input's text as the terminal drew it. Not the
//! agents panel, which is navigation, nor the chat panel while it shows
//! the graph, the flow view or SWARM, where a drag pans; nor anything
//! while a modal, a prompt or a menu holds the pointer.

use super::super::{contains, App, AppState, DetailView, InputDragPoint, Pane};
use ratatui::layout::Position;

impl App {
    /// Whether a drag is selecting text: a selection in a panel or a
    /// docked list that has left the cell it started on, or a press on a
    /// field's or the input's text being dragged. A press on a link or a
    /// row that has not moved is not, so it keeps its own cursor.
    #[must_use]
    pub fn selecting_text(&self) -> bool {
        let panel = self.select.selecting.is_some()
            && (self.select.selection.as_ref()).is_some_and(|selection| !selection.is_empty());
        panel || self.field_dragging() || self.input_dragging()
    }

    /// Whether screen cell `column`, `row` is on text a press there would
    /// start selecting, with nothing a click acts on over it.
    #[must_use]
    pub fn over_selectable_text(&self, column: u16, row: u16) -> bool {
        if !self.pointer_reaches_text(column, row) {
            return false;
        }
        if self.field_at(column, row).is_some() || self.on_input_text(column, row) {
            return true;
        }
        if self.hover_target(column, row).is_some() {
            return false;
        }
        (self.panel_at(column, row))
            .is_some_and(|panel| self.panel_text_at(panel, Position::new(column, row)))
    }

    /// Whether the pointer at the cell reaches what the screen draws
    /// there: no modal, prompt, open menu, notice or scrollbar takes it.
    fn pointer_reaches_text(&self, column: u16, row: u16) -> bool {
        self.modal().is_none()
            && matches!(self.state(), AppState::Idle | AppState::Processing)
            && !self.on_context_menu(column, row)
            && !self.on_notice(column, row)
            && !self.on_scrollbar(column, row)
    }

    /// Whether the cell is on a character of the input's text as the
    /// terminal drew it.
    fn on_input_text(&self, column: u16, row: u16) -> bool {
        contains(self.areas.input, column, row)
            && (self.input.cells.as_ref()).is_some_and(|cells| {
                matches!(cells.point_at(column, row), Some(InputDragPoint::Char(_)))
            })
    }

    /// Whether `at` is on `panel`'s text: its scroll view or the area a
    /// selection there is limited to.
    fn panel_text_at(&self, panel: Pane, at: Position) -> bool {
        if panel == Pane::Chat && self.chat_pans() {
            return false;
        }
        self.scroll_view_at(panel, at).is_some()
            || self
                .selectable_area(panel)
                .is_some_and(|area| area.contains(at))
    }

    /// Whether a drag on the chat panel pans what it shows rather than
    /// selecting: the graph, the flow view or SWARM.
    fn chat_pans(&self) -> bool {
        match &self.detail.view {
            Some(view) => matches!(view, DetailView::Graph),
            None => self.flow.is_open() || self.swarm.is_open(),
        }
    }
}
