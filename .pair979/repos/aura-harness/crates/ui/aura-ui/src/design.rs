//! The design system's tokens: the sizes, spacing and motion every AURA
//! front end shares, in one place so a header, a row, an icon, a button
//! and a fold look and move the same in every panel.
//!
//! This module is renderer-agnostic: columns are grid cells, sizes the
//! desktop draws are computed from its cell, and motion is a progress
//! from 0 to 1 over a [`Duration`]. Colors live with the theme
//! (`aura_ui_widgets::design`), which names the roles over these tokens.
//! `docs/design-system.md` describes them and where each is used.
//!
//! ```text
//!  ▾  ACTIVE                        3     a heading
//!  ●  rust-engineer              REN4     an item row
//! ^  ^^ ^
//! |  |  `-- NAME_COLUMN: where every label and name starts
//! |  `----- ICON_COLUMNS wide, then ICON_GAP
//! `-------- ROW_INSET
//! ```

use std::time::Duration;
use zui::motion::{Easing, MotionSpec};

/// The blank a row or a heading starts with inside its panel's border,
/// and leaves before the right border.
pub const ROW_INSET: usize = 1;

/// Columns of a row's icon column: wide enough for the aura ring, a
/// two-cell icon or a fold chevron, so names line up whatever the icon.
pub const ICON_COLUMNS: usize = 2;

/// The blank between the icon column and the name.
pub const ICON_GAP: usize = 1;

/// The column every heading label and item name starts at.
pub const NAME_COLUMN: usize = ROW_INSET + ICON_COLUMNS + ICON_GAP;

/// Least columns inside a menu's frame, padding included, so a menu of
/// short labels is still a comfortable card rather than a sliver. The
/// menu's least width with its frame is the Aura theme's
/// `size.menu-min-width` (`zui::kit::aura::MENU_MIN_COLUMNS`).
pub const MENU_MIN_WIDTH: usize = 24;

/// The blank between two buttons side by side, past the padding each
/// has: a heading's actions, a section's buttons. In a front end that
/// draws pixels it keeps the hover fills of neighbouring buttons apart.
pub const BUTTON_GAP: usize = 1;

/// Rows a heading takes: one, with no blank row after its content.
pub const HEADING_ROWS: usize = 1;

/// Blank rows between two blocks of a chat (two messages, a message and
/// a run of tool rows), and between an author's name and tool rows that
/// open a message: rows of steps are set off like a paragraph wherever
/// they fall. A front end that draws pixels makes it one line of prose.
pub const MESSAGE_GAP_ROWS: usize = 1;

/// How long a fold takes: a chevron turning, and the list under it
/// opening or closing. Every collapsible uses it. It is the Aura
/// theme's `duration.fold`.
pub const FOLD: Duration = zui::kit::aura::FOLD;

/// The fold's motion as zui takes it: [`FOLD`] on cubic ease-out. Every
/// zui component of the app moves on it (`zui::style::token::DURATION_FOLD`
/// and `EASING_STANDARD`, which the Aura theme, `zui::kit::aura`, sets).
pub const FOLD_MOTION: MotionSpec = MotionSpec::new(FOLD, Easing::CubicOut);

/// How long a copy button shows that it copied before it reverts: the
/// Aura theme's `duration.copied`.
pub const COPIED_FLASH: Duration = zui::kit::aura::COPIED;

/// How long the block a jump lands on (a HISTORY click) flashes in the
/// accent: it holds for one [`FOLD`], then fades back over one more, so
/// the flash is built from the fold motion rather than a timing of its
/// own. A front end that cannot fade (a terminal) shows it whole for
/// this long.
pub const JUMP_FLASH: Duration = FOLD.saturating_mul(2);

/// The side, in whole pixels, of every icon button's square in a front
/// end that draws pixels, for cells `cell_h` pixels tall: 14/9 of a row
/// (28 px at the default 14 px font, whose cells are 18 px), so the
/// hover fill leaves 6 px on each side of the 16 px icon. The window's
/// title bar boxes, the panel bars' icon boxes and every icon-only
/// [`ButtonSize`] button, small, large or square, are this square, with
/// an [`IconSize::Large`] icon in the middle, no border and corners
/// rounded to [`ICON_BUTTON_RADIUS`]. It is worked out from the font's
/// cell, not the row's, so a taller list row keeps the same square.
#[must_use]
pub fn icon_button_side(cell_h: f32) -> f32 {
    (cell_h * 14.0 / 9.0).round()
}

/// The corner radius, in pixels, of every icon button's hover fill in a
/// front end that draws pixels.
pub const ICON_BUTTON_RADIUS: u8 = 3;

/// The two sizes of an icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum IconSize {
    /// In a row's icon column, a heading or a small button: two cells
    #[default]
    Small,
    /// In a bar or a large button: a square box of four cells, a blank
    /// on each side of the icon
    Large,
}

impl IconSize {
    /// Grid columns the icon takes.
    #[must_use]
    pub const fn columns(self) -> usize {
        match self {
            Self::Small => ICON_COLUMNS,
            Self::Large => ICON_COLUMNS + 2,
        }
    }

    /// The icon's side in pixels, for cells `cell_w` by `cell_h` pixels.
    /// Small is the largest even size that fits two cells across and one
    /// down (16 px at the default 14 px font). Large is drawn in a box
    /// `box_w` by `box_h` with strokes `line` pixels thick: as big as
    /// makes Carbon's 2-unit lines `line` pixels thick, smaller in a box
    /// without room for that and a `line` around it.
    #[must_use]
    pub fn pixels(
        self,
        (cell_w, cell_h): (f32, f32),
        (box_w, box_h, line): (f32, f32, f32),
    ) -> f32 {
        match self {
            Self::Small => ((cell_w * 2.0).min(cell_h) / 2.0).floor().max(1.0) * 2.0,
            Self::Large => {
                let room = ((box_w.min(box_h) - 2.0 * line) / 2.0).floor() * 2.0;
                (16.0 * line).min(room).max(2.0)
            }
        }
    }
}

/// The sizes of a button. All are one row tall; they differ in the
/// padding on each side of what they show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ButtonSize {
    /// Inside a row or a heading
    #[default]
    Small,
    /// In a bar, a dialog or a page header
    Large,
    /// An icon alone with no padding: an [`IconSize::Small`] icon,
    /// [`ICON_COLUMNS`] by one row, which is square on the grid (a cell
    /// is about twice as tall as it is wide). The desktop draws its icon
    /// at [`IconSize::pixels`] for `Small`, centred in the two cells. The
    /// dock's icons are these.
    Square,
}

impl ButtonSize {
    /// Blank columns on each side of the button's content.
    #[must_use]
    pub const fn padding(self) -> usize {
        match self {
            Self::Small => 1,
            Self::Large => 2,
            Self::Square => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_start_after_the_inset_the_icon_column_and_its_gap() {
        assert_eq!(NAME_COLUMN, 4);
        assert_eq!(IconSize::Small.columns(), ICON_COLUMNS);
        assert_eq!(HEADING_ROWS, 1);
    }

    #[test]
    fn a_jump_flash_lasts_two_folds() {
        assert_eq!(JUMP_FLASH, FOLD * 2);
    }

    #[test]
    fn icon_sizes_are_even_and_large_is_boxed() {
        assert!((IconSize::Small.pixels((8.4, 18.0), (0.0, 0.0, 1.0)) - 16.0).abs() < 0.01);
        assert!((IconSize::Large.pixels((8.4, 18.0), (40.0, 40.0, 1.0)) - 16.0).abs() < 0.01);
        assert!((IconSize::Large.pixels((8.4, 18.0), (12.0, 12.0, 1.0)) - 10.0).abs() < 0.01);
        assert_eq!(IconSize::Large.columns(), 4);
    }

    #[test]
    fn large_buttons_pad_more_than_small_ones() {
        assert_eq!(ButtonSize::Small.padding(), 1);
        assert_eq!(ButtonSize::Large.padding(), 2);
    }

    #[test]
    fn an_icon_buttons_square_pads_its_large_icon_six_pixels_each_side() {
        let side = icon_button_side(18.0);
        assert!((side - 28.0).abs() < f32::EPSILON);
        let icon = IconSize::Large.pixels((8.4, 18.0), (side, side, 1.0));
        assert!((icon - 16.0).abs() < f32::EPSILON);
        assert!(((side - icon) / 2.0 - 6.0).abs() < f32::EPSILON);
        assert!((icon_button_side(36.0) - 56.0).abs() < f32::EPSILON);
        assert_eq!(ICON_BUTTON_RADIUS, 3);
    }

    #[test]
    fn a_square_button_has_no_padding() {
        assert_eq!(ButtonSize::Square.padding(), 0);
    }

    #[test]
    fn buttons_side_by_side_leave_one_column_between_them() {
        assert_eq!(BUTTON_GAP, 1);
    }
}
