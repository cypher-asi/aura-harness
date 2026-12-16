//! Dragging a panel's scrollbar: the chat's and every side panel's, the
//! same way.
//!
//! The renderer records each scrollbar it drew: on the chat panel's right
//! border, the conversation's or that of a record, process or file shown
//! over it; on every other panel's, its tab's list or document (see
//! [`panel`]).
//! A left press on that column grabs it, and so does one on the blank
//! columns between it and the text, up to [`REACH`] of them: one column
//! is a thin thing to hit, and in the desktop window the column right of
//! it belongs to the divider. Pressed on the thumb's rows, the thumb
//! keeps the row it was taken by and the view stays put; pressed above or
//! below it, the thumb jumps to center on the pointer. Dragging then moves
//! the thumb with the pointer, and the view follows: the thumb's top row
//! in the track maps to the first row on screen in proportion, as ratatui
//! draws it, clamped to the list. At either end of its travel the thumb
//! shows that end of the list, however many rows its last track row
//! stands for, so a chat dragged to the bottom follows new output again.
//! Letting go releases it. Nothing under the scrollbar takes the press:
//! no text is selected, no row is pressed and no highlight moves.
//!
//! Menus and lists drawn over the bottom of a track (the ATTACHED images,
//! `/todos`, the slash and `@` menus over the chat, a context menu or the
//! notice over a side panel) cover it there; the rows they cover are
//! theirs to press, not the scrollbar's.

mod area;
mod panel;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use area::REACH;
pub(crate) use area::{ScrollTarget, ScrollbarArea};
pub(crate) use panel::PanelBar;

use super::{App, DetailView};
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;

/// A scrollbar held with the left button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollbarGrab {
    target: ScrollTarget,
    /// Rows from the thumb's top to the pointer
    anchor: usize,
}

impl App {
    /// Record the scrollbar drawn on the chat panel this frame, or that
    /// none was. Called once it is drawn into `buffer`, whose cells on its
    /// track then tell what is drawn over it later in the frame (see
    /// [`Self::trim_covered_scrollbar`]).
    pub(crate) fn set_chat_scrollbar(&mut self, scrollbar: Option<ScrollbarArea>, buffer: &Buffer) {
        self.select.scrollbar_cells.clear();
        if let Some(track) = scrollbar.map(|bar| bar.track) {
            self.select.scrollbar_cells = track_cells(track, buffer);
        }
        self.areas.scrollbar = scrollbar;
    }

    /// Leave the rows at the bottom of each scrollbar's track that were
    /// drawn over since it was, by `buffer`'s cells at the end of the
    /// frame, to what covers them.
    pub(crate) fn trim_covered_scrollbar(&mut self, buffer: &Buffer) {
        if let Some(bar) = self.areas.scrollbar.as_mut() {
            bar.open = open_rows(bar.track, &self.select.scrollbar_cells, buffer);
        }
        for bar in &mut self.select.panel_scrollbars {
            bar.area.open = open_rows(bar.area.track, &bar.cells, buffer);
        }
    }

    /// Whether a scrollbar is held.
    pub(crate) const fn scrollbar_held(&self) -> bool {
        self.select.scrollbar_grab.is_some()
    }

    /// Grab, drag or let go of a panel's scrollbar with the left button.
    /// Returns whether the event was the scrollbar's.
    pub(super) fn scrollbar_mouse(
        &mut self,
        kind: crossterm::event::MouseEventKind,
        column: u16,
        row: u16,
    ) -> bool {
        use crossterm::event::{MouseButton, MouseEventKind};
        match kind {
            MouseEventKind::Down(MouseButton::Left) => self.grab_scrollbar(column, row),
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(grab) = self.select.scrollbar_grab else {
                    return false;
                };
                self.drag_scrollbar(grab, row);
                true
            }
            MouseEventKind::Up(MouseButton::Left) => self.select.scrollbar_grab.take().is_some(),
            _ => false,
        }
    }

    /// Whether a press at `column`, `row` takes hold of a scrollbar: a
    /// panel's right border where it draws one, and the blank columns
    /// beside it.
    #[must_use]
    pub fn on_scrollbar(&self, column: u16, row: u16) -> bool {
        self.scrollbar_at(column, row).is_some()
    }

    /// The scrollbar a press at `column`, `row` takes hold of: the chat's
    /// first, then the other panels'.
    fn scrollbar_at(&self, column: u16, row: u16) -> Option<ScrollbarArea> {
        let panels = self.select.panel_scrollbars.iter().map(|bar| bar.area);
        self.areas
            .scrollbar
            .into_iter()
            .chain(panels)
            .find(|bar| bar.covers(column, row))
    }

    /// The scrollbar drawn for `target` in the last frame.
    fn scrollbar_of(&self, target: ScrollTarget) -> Option<ScrollbarArea> {
        let panels = self.select.panel_scrollbars.iter().map(|bar| bar.area);
        self.areas
            .scrollbar
            .into_iter()
            .chain(panels)
            .find(|bar| bar.target == target)
    }

    /// Take hold of the scrollbar under `column`, `row`, if there is one.
    fn grab_scrollbar(&mut self, column: u16, row: u16) -> bool {
        let Some(bar) = self.scrollbar_at(column, row) else {
            return false;
        };
        let (start, length) = bar.thumb();
        let at = usize::from(row - bar.track.y);
        let on_thumb = (start..start + length).contains(&at);
        let grab = ScrollbarGrab {
            target: bar.target,
            anchor: if on_thumb { at - start } else { length / 2 },
        };
        self.clear_selection();
        self.select.scrollbar_grab = Some(grab);
        if !on_thumb {
            self.drag_scrollbar(grab, row);
        }
        true
    }

    /// Move the held scrollbar's thumb to the pointer on `row`. A
    /// scrollbar that is no longer drawn lets go.
    fn drag_scrollbar(&mut self, grab: ScrollbarGrab, row: u16) {
        let Some(bar) = self.scrollbar_of(grab.target) else {
            self.select.scrollbar_grab = None;
            return;
        };
        let top = usize::from(row.saturating_sub(bar.track.y)).saturating_sub(grab.anchor);
        let first = bar.first_at(top);
        // A thumb already on `top` stays put: a track row stands for
        // several list rows, and mapping it back would round them away.
        // At either end of its travel it goes all the way.
        let now = ScrollbarArea {
            first: self.scrollbar_first(bar),
            ..bar
        };
        if now.thumb().0 == top && first != 0 && first != bar.last {
            return;
        }
        match bar.target {
            ScrollTarget::Chat => self.scroll_chat_to_row(bar, first),
            ScrollTarget::Detail => {
                if self.detail.view.as_ref().is_some_and(DetailView::scrolls) {
                    self.detail.scroll = first;
                    self.detail_scrolled();
                }
            }
            ScrollTarget::Panel(_) => {
                if !self.scroll_panel_to(bar, first) {
                    self.select.scrollbar_grab = None;
                }
            }
        }
    }

    /// First row the next frame shows under `bar`, as scrolled since it
    /// was drawn.
    fn scrollbar_first(&self, bar: ScrollbarArea) -> usize {
        match bar.target {
            ScrollTarget::Chat => bar.last - self.scroll_offset.min(bar.last),
            ScrollTarget::Detail => self.detail.scroll.min(bar.last),
            ScrollTarget::Panel(_) => bar.first,
        }
    }

    /// Show the conversation from row `first` of the `bar` last drawn.
    /// The offset counts rows below the screen, as the wheel and the
    /// smooth scroll move it, so the last row keeps following new output.
    fn scroll_chat_to_row(&mut self, bar: ScrollbarArea, first: usize) {
        self.scroll_offset = bar.last.saturating_sub(first);
    }
}

impl DetailView {
    /// Whether the view scrolls by source line under a scrollbar.
    const fn scrolls(&self) -> bool {
        !matches!(self, Self::Graph)
    }
}

/// The cells of `track` in `buffer`, as drawn so far this frame.
fn track_cells(track: Rect, buffer: &Buffer) -> Vec<Cell> {
    (track.y..track.bottom())
        .map(|y| buffer.cell((track.x, y)).cloned().unwrap_or_default())
        .collect()
}

/// Rows of `track`, from its top, whose cells in `buffer` are still the
/// `drawn` ones.
fn open_rows(track: Rect, drawn: &[Cell], buffer: &Buffer) -> u16 {
    let open = (track.y..track.bottom())
        .zip(drawn)
        .take_while(|&(y, cell)| buffer.cell((track.x, y)) == Some(cell))
        .count();
    u16::try_from(open).unwrap_or(u16::MAX)
}
