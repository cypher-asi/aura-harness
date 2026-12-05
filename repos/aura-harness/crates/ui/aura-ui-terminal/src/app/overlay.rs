//! The popups over a frame as a layer of their own: the right-click menu
//! and its submenu, the hover cards (a channel's agents at work, a
//! channel member), the context card, the slash and mention menus, and
//! the power menu.
//!
//! The popups are drawn over the frame as in a terminal, and each tells
//! where it was drawn. The cells under them, as they were before any
//! popup, are kept here. While the frame is recorded for a front end
//! (its content runs, prose rows, list bands, the chat's and canvases'
//! clips), the popups are lifted off ([`App::lift_overlay`]), so all of
//! that describes the frame as it is with no popup open; then they are
//! put back ([`App::lower_overlay`]). The clickable areas a popup hides
//! are still dropped against the frame with the popups on it.
//!
//! A front end that paints the grid itself puts the kept cells back
//! ([`Overlay::restore`]), paints that frame, and paints the popups'
//! boxes on top, their words in the content face where
//! [`Overlay::content_runs`] says: opening, hovering or closing a popup
//! moves nothing under it.
//!
//! Invariants:
//! - The overlay is emptied as each frame starts and holds a box only
//!   for a popup drawn in that frame; none is drawn under a modal, but
//!   the power menu, which is the modal, is a popup of its own.
//! - Every box keeps the cells from before the first popup was drawn, so
//!   the boxes may overlap and be put back in any order.
//! - The grid is assumed to start at column 0 of row 0, as a front end's
//!   full-screen grid does.

use super::prose::{clear_icon_marks, clear_terminal_marks, content_runs_in};
use super::{App, ContentRun};
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Position, Rect};

/// One popup's box, what it hid, and what it drew.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Popup {
    /// The box's cells on screen
    area: Rect,
    /// The cells under it before any popup was drawn, row after row
    under: Vec<Cell>,
    /// Its cells as drawn, row after row, kept while it is lifted off
    drawn: Vec<Cell>,
}

/// The popups drawn over the last frame, and what they hid.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overlay {
    popups: Vec<Popup>,
    /// The popups' own words in the content face
    content: Vec<ContentRun>,
}

impl Overlay {
    /// The popups drawn in `areas` over `under`, the frame as it was
    /// before any of them.
    pub(crate) fn new(under: &Buffer, areas: impl IntoIterator<Item = Rect>) -> Self {
        let popups = areas
            .into_iter()
            .map(|area| area.intersection(under.area))
            .filter(|area| !area.is_empty())
            .map(|area| Popup {
                area,
                under: cells_of(under, area),
                drawn: Vec::new(),
            })
            .collect();
        Self {
            popups,
            content: Vec::new(),
        }
    }

    /// Whether no popup was drawn in the last frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.popups.is_empty()
    }

    /// Where the popups were drawn, in the order they were.
    pub fn areas(&self) -> impl Iterator<Item = Rect> + '_ {
        self.popups.iter().map(|popup| popup.area)
    }

    /// Whether a popup was drawn over the cell at `x`, `y`.
    #[must_use]
    pub fn covers(&self, x: u16, y: u16) -> bool {
        self.areas().any(|area| area.contains(Position::new(x, y)))
    }

    /// The popups' own words in the content face.
    #[must_use]
    pub fn content_runs(&self) -> &[ContentRun] {
        &self.content
    }

    /// Put the cells the popups hid back into `cells`, a grid `cols` wide
    /// as the frame was drawn, which gives the frame with no popup.
    pub fn restore(&self, cells: &mut [Cell], cols: u16) {
        for popup in &self.popups {
            write(cells, cols, popup.area, &popup.under);
        }
    }

    /// Keep what the popups drew and put back what they hid.
    fn lift(&mut self, buffer: &mut Buffer) {
        let cols = buffer.area.width;
        for popup in &mut self.popups {
            popup.drawn = cells_of(buffer, popup.area);
        }
        self.restore(&mut buffer.content, cols);
    }

    /// Draw the popups again, as they were before [`Self::lift`], keeping
    /// the cells under them as the frame was recorded, marks taken.
    fn lower(&mut self, buffer: &mut Buffer) {
        let cols = buffer.area.width;
        for popup in &mut self.popups {
            popup.under = cells_of(buffer, popup.area);
        }
        for popup in &mut self.popups {
            let drawn = std::mem::take(&mut popup.drawn);
            write(&mut buffer.content, cols, popup.area, &drawn);
        }
    }
}

/// The cells of `buffer` in `area`, row after row.
fn cells_of(buffer: &Buffer, area: Rect) -> Vec<Cell> {
    (area.y..area.bottom())
        .flat_map(|y| (area.x..area.right()).map(move |x| (x, y)))
        .filter_map(|at| buffer.cell(at).cloned())
        .collect()
}

/// Write `from`, the cells of `area` row after row, into `cells`, a grid
/// `cols` wide.
fn write(cells: &mut [Cell], cols: u16, area: Rect, from: &[Cell]) {
    let width = usize::from(area.width).max(1);
    for (dy, row) in from.chunks(width).enumerate() {
        let y = usize::from(area.y) + dy;
        for (dx, cell) in row.iter().enumerate() {
            let x = usize::from(area.x) + dx;
            if x >= usize::from(cols) {
                continue;
            }
            if let Some(slot) = cells.get_mut(y * usize::from(cols) + x) {
                slot.clone_from(cell);
            }
        }
    }
}

impl App {
    /// The popups drawn over the last frame and what they hid.
    #[must_use]
    pub const fn overlay(&self) -> &Overlay {
        &self.overlay
    }

    /// Keep `overlay` as this frame's popups.
    pub(crate) fn set_overlay(&mut self, overlay: Overlay) {
        self.overlay = overlay;
    }

    /// Take the popups off `buffer` while the frame is recorded.
    pub(crate) fn lift_overlay(&mut self, buffer: &mut Buffer) {
        self.overlay.lift(buffer);
    }

    /// Put the popups back over `buffer`, once the frame under them is
    /// recorded, and take their own content-face words and marks.
    pub(crate) fn lower_overlay(&mut self, buffer: &mut Buffer) {
        if self.overlay.is_empty() {
            return;
        }
        self.overlay.lower(buffer);
        // The frame's marks are cleared already: those left are the popups'.
        self.overlay.content = content_runs_in(buffer);
        clear_terminal_marks(buffer);
        if !self.front_end_draws_icons() {
            clear_icon_marks(buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;

    fn grid(text: &str, width: u16) -> Buffer {
        let height = u16::try_from(text.len()).unwrap() / width;
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
        for (index, c) in text.chars().enumerate() {
            let index = u16::try_from(index).unwrap();
            buffer[(index % width, index / width)].set_char(c);
        }
        buffer
    }

    /// `before` with a menu at the top left and a submenu over its right
    /// end, and the overlay of the two.
    fn with_popups(before: &Buffer) -> (Buffer, Overlay, [Rect; 2]) {
        let mut buffer = before.clone();
        let (menu, submenu) = (Rect::new(0, 0, 3, 3), Rect::new(2, 1, 2, 2));
        for y in 0..3 {
            buffer.set_string(0, y, "MMM", Style::default());
        }
        for y in 1..3 {
            buffer.set_string(2, y, "SS", Style::default());
        }
        (
            buffer,
            Overlay::new(before, [menu, submenu]),
            [menu, submenu],
        )
    }

    #[test]
    fn restoring_overlapping_popups_gives_the_frame_before() {
        let before = grid("abcdefghijklmnop", 4);
        let (mut buffer, overlay, areas) = with_popups(&before);
        assert!(overlay.covers(3, 2) && overlay.covers(0, 0));
        assert!(!overlay.covers(3, 0), "beside the boxes");
        assert_eq!(overlay.areas().collect::<Vec<_>>(), areas);
        overlay.restore(&mut buffer.content, 4);
        assert_eq!(buffer, before);
    }

    #[test]
    fn lifting_and_lowering_the_popups_gives_back_the_frame_with_them() {
        let before = grid("abcdefghijklmnop", 4);
        let (drawn, mut overlay, _) = with_popups(&before);
        let mut buffer = drawn.clone();
        overlay.lift(&mut buffer);
        assert_eq!(buffer, before, "lifted, the frame with no popup");
        overlay.lower(&mut buffer);
        assert_eq!(buffer, drawn, "lowered, the popups as drawn");
    }

    #[test]
    fn a_box_past_the_screen_keeps_only_the_cells_on_it() {
        let before = grid("abcdef", 3);
        let overlay = Overlay::new(&before, [Rect::new(2, 1, 4, 4)]);
        assert_eq!(overlay.areas().collect::<Vec<_>>(), [Rect::new(2, 1, 1, 1)]);
        let mut cells = Buffer::empty(before.area).content;
        overlay.restore(&mut cells, 3);
        assert_eq!(cells[5].symbol(), "f");
    }
}
