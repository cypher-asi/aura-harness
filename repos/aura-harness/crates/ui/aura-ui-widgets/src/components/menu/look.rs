//! The context menu's look, all in one place: its frame, its fill, the
//! highlight, the blank around the words, and the sizes a front end that
//! paints the menu by the pixel lays it out with.
//!
//! - A row's words keep [`PAD`] blank columns from each side of the
//!   frame, a label keeps [`MARK_GAP`] from the submenu mark, and the
//!   inside of the frame is at least [`MIN_WIDTH`] columns. On a screen
//!   too narrow for that, the menu falls back to [`TIGHT_PAD`] and
//!   [`TIGHT_MARK_GAP`], and only then cuts a label with `…`.
//! - The frame is the popup card's ([`popup_border`]): in a terminal the
//!   rounded box characters; where the front end draws shapes itself, a
//!   border [`BORDER_WIDTH`] thick on the frame cells' outer side with
//!   its corners rounded to [`CORNER_RADIUS`] (1 px and 3 px on a plain
//!   display).
//! - The menu is filled with the card's fill, its border in the card's
//!   border colour.
//! - The highlighted row is lit in the card's hover fill full bleed:
//!   across the frame's side cells too, from border to border.
//! - Where the front end paints by the pixel, a row is
//!   [`HOSTED_ROW_PITCH`] cells tall and [`HOSTED_PAD`] of a cell is
//!   left blank inside the frame above the first row and below the last.

use crate::components::popup_border;
use crate::design::{card_border, card_fill, card_hover};
use crate::themes::Theme;
use ratatui::{
    style::{Color, Style},
    widgets::{Block, Borders},
};

pub use aura_ui::popup::{BORDER_WIDTH, CORNER_RADIUS};

/// Blank columns on each side of a row's words, inside the frame: a
/// large button's padding (`ButtonSize::Large`), so the words breathe.
pub const PAD: usize = 2;
/// Least columns inside the frame, padding included, so a menu of short
/// labels is still a comfortable card rather than a sliver.
pub const MIN_WIDTH: usize = aura_ui::design::MENU_MIN_WIDTH;
/// Least blank columns between a label and the submenu mark: the
/// name column's start (`NAME_COLUMN`), so the mark reads apart from the
/// words.
pub const MARK_GAP: usize = 4;
/// [`PAD`] when the screen is too narrow for the comfortable menu.
pub const TIGHT_PAD: usize = 1;
/// [`MARK_GAP`] when the screen is too narrow for the comfortable menu.
pub const TIGHT_MARK_GAP: usize = 1;
/// Columns the submenu mark takes (`Icon::Submenu`, one cell).
pub(super) const MARK_WIDTH: usize = 1;

/// How tall a row is, in cell heights, where the front end paints the
/// menu by the pixel: taller than a cell, so the rows have room above
/// and below their words.
pub const HOSTED_ROW_PITCH: f32 = 1.5;

/// The blank inside the frame above the first row and below the last,
/// in cell heights, where the front end paints the menu by the pixel.
pub const HOSTED_PAD: f32 = 0.5;

/// The menu's fill.
#[must_use]
pub const fn fill(theme: &Theme) -> Color {
    card_fill(theme)
}

/// The highlighted row's fill.
#[must_use]
pub const fn highlight(theme: &Theme) -> Color {
    card_hover(theme)
}

/// The menu's frame, its edges the front end's own characters when
/// `hosted`.
pub(super) fn frame(hosted: bool, theme: &Theme) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_set(popup_border(hosted))
        .border_style(Style::default().fg(card_border(theme)))
        .style(Style::default().bg(fill(theme)))
}

/// A row's words in `fg`: in `faint` when disabled, on the highlight
/// when lit.
pub(super) fn row_style(theme: &Theme, fg: Color, (lit, disabled): (bool, bool)) -> Style {
    let fg = if disabled { theme.colors.faint } else { fg };
    let style = Style::default().fg(fg);
    if lit {
        style.bg(highlight(theme))
    } else {
        style
    }
}
