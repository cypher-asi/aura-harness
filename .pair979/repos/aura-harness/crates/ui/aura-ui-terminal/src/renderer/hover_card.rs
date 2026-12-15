//! Where the hover cards of the terminal go and how they are drawn: in
//! the popup frame (`components::render_popup`), a rounded `card_border`
//! round `card_fill` with a blank column inside each border, cleared over
//! what is under it and kept on screen. The card of a channel's agents at
//! work (`channel_active_card`), the card of a channel member
//! (`member_card`) and the card of what fills the context
//! (`context_popup`) draw their lines in it; the context card, which can
//! be taller than its room, draws them scrolled ([`draw_scrolled`]).
//! Where the desktop draws the frame, its edges are the hosted characters
//! it paints as one border on the card's outside.

use crate::components::{
    render_popup, render_popup_scrolled, POPUP_FRAME_COLUMNS, POPUP_FRAME_ROWS,
};
use crate::{App, Theme};
use ratatui::{layout::Rect, text::Line, Frame};

/// Fewest columns a card takes, borders included.
pub(super) const MIN_WIDTH: usize = 28;
/// Most columns a card takes, borders included.
pub(super) const MAX_WIDTH: usize = 48;
/// Columns of the borders and the blank inside each.
pub(super) const FRAME_COLUMNS: usize = POPUP_FRAME_COLUMNS;
/// Rows of the borders.
pub(super) const FRAME_ROWS: usize = POPUP_FRAME_ROWS;

/// The card's area: `size` at `anchor`, moved left and up as far as it
/// needs to stay on `screen`.
pub(super) fn place(screen: Rect, (x, y): (u16, u16), (width, height): (u16, u16)) -> Rect {
    let width = width.min(screen.width);
    let height = height.min(screen.height);
    let right = screen.x + screen.width;
    let bottom = screen.y + screen.height;
    Rect::new(
        x.min(right - width).max(screen.x),
        y.min(bottom - height).max(screen.y),
        width,
        height,
    )
}

/// Rows a card of `lines` takes, borders included.
pub(super) fn height_of(lines: usize) -> u16 {
    u16::try_from(lines + FRAME_ROWS).unwrap_or(u16::MAX)
}

/// The columns of a card left of the panel whose rows are `rows`,
/// borders included: [`MAX_WIDTH`], or the room left of the panel when
/// that is less, never under [`MIN_WIDTH`] unless the screen is narrower
/// still.
pub(super) fn width_left_of(screen: Rect, rows: Rect) -> usize {
    let room = usize::from(rows.x.saturating_sub(screen.x + 1));
    MAX_WIDTH
        .min(room)
        .max(MIN_WIDTH)
        .min(usize::from(screen.width))
        .max(FRAME_COLUMNS + 1)
}

/// Where a card of `size` goes left of the panel whose rows are `rows`:
/// its right edge a column left of them, its top on screen row `row`,
/// kept on `screen`.
pub(super) fn left_of(screen: Rect, (row, rows): (u16, Rect), size: (u16, u16)) -> Rect {
    let x = rows.x.saturating_sub(size.0.saturating_add(1));
    place(screen, (x, row), size)
}

/// Draw `lines` in a card over `area`, clearing what is under it. Its
/// edges are the hosted characters while the front end draws shapes
/// itself; a terminal with the icon font has no glyphs for them.
pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    lines: Vec<Line<'static>>,
    app: &App,
    theme: &Theme,
) {
    render_popup(frame, area, lines, app.front_end_draws_icons(), theme);
}

/// Draw `lines` from line `first` in a card over `area`, as [`draw`]
/// does, with the popup's thumb when they are more than its rows.
pub(super) fn draw_scrolled(
    frame: &mut Frame,
    area: Rect,
    lines: Vec<Line<'static>>,
    first: usize,
    app: &App,
    theme: &Theme,
) {
    let hosted = app.front_end_draws_icons();
    render_popup_scrolled(frame, area, lines, first, hosted, theme);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_moves_left_and_up_to_stay_on_screen() {
        let screen = Rect::new(0, 0, 100, 30);
        assert_eq!(place(screen, (40, 5), (30, 8)), Rect::new(40, 5, 30, 8));
        assert_eq!(place(screen, (90, 28), (30, 8)), Rect::new(70, 22, 30, 8));
        assert_eq!(place(screen, (0, 0), (120, 40)), Rect::new(0, 0, 100, 30));
    }
}
