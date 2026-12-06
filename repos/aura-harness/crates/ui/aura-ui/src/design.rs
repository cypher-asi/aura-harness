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

use std::time::{Duration, Instant};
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
/// menu's least width with its frame is zui's `size.menu-min-width`
/// ([`crate::zui_look::tokens`]).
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
/// opening or closing. Every collapsible uses it.
pub const FOLD: Duration = Duration::from_millis(150);

/// The fold's motion as zui takes it: [`FOLD`] on cubic ease-out. Every
/// zui component of the app moves on it (`zui::style::token::DURATION_FOLD`
/// and `EASING_STANDARD`, set from here by [`crate::zui_look::tokens`]).
pub const FOLD_MOTION: MotionSpec = MotionSpec::new(FOLD, Easing::CubicOut);

/// How long a copy button shows that it copied before it reverts.
pub const COPIED_FLASH: Duration = Duration::from_secs(2);

/// How long the block a jump lands on (a HISTORY click) flashes in the
/// accent: it holds for one [`FOLD`], then fades back over one more, so
/// the flash is built from the fold motion rather than a timing of its
/// own. A front end that cannot fade (a terminal) shows it whole for
/// this long.
pub const JUMP_FLASH: Duration = FOLD.saturating_mul(2);

/// How strong a jump's flash is `since` it started, 1 to 0: whole for
/// one [`FOLD`], then fading out on the fold's curve, gone from
/// [`JUMP_FLASH`] on.
#[must_use]
pub fn jump_flash_strength(since: Duration) -> f32 {
    if since >= JUMP_FLASH {
        return 0.0;
    }
    since
        .checked_sub(FOLD)
        .map_or(1.0, |fading| 1.0 - fold_progress(fading))
}

/// How far along a fold is `since` it started, 0 to 1, easing out
/// (cubic): quick at first, settling into place.
#[must_use]
pub fn fold_progress(since: Duration) -> f32 {
    FOLD_MOTION
        .easing
        .apply(since.as_secs_f32() / FOLD.as_secs_f32())
}

/// One collapsible opening or closing: the shared fold motion every
/// front end that animates a fold runs on. Opening and closing are the
/// same motion, [`FOLD`] long and eased by [`fold_progress`]; only which
/// end is `from` differs. It reads no clock: each call is told the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldMotion {
    started: Instant,
}

impl FoldMotion {
    /// A fold starting at `now`.
    #[must_use]
    pub const fn starting(now: Instant) -> Self {
        Self { started: now }
    }

    /// How far along it is at `now`, 0 to 1, eased.
    #[must_use]
    pub fn progress(self, now: Instant) -> f32 {
        fold_progress(now.saturating_duration_since(self.started))
    }

    /// Whether it is still moving at `now`.
    #[must_use]
    pub fn running(self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < FOLD
    }

    /// The value going from `from` to `to` at `now`: a height, an
    /// angle, a row's top.
    #[must_use]
    pub fn between(self, from: f32, to: f32, now: Instant) -> f32 {
        from + (to - from) * self.progress(now)
    }

    /// The same fold turned back at `now`, as a click on a collapsible
    /// still opening or closing does: the motion back from where this one
    /// has got to, on the same curve, `1 - progress` along at `now` so
    /// nothing jumps, and over by [`FOLD`] after it started back, sooner
    /// the less way it has to go.
    #[must_use]
    pub fn reversed(self, now: Instant) -> Self {
        let done = self.progress(now);
        // Back `1 - done` along the curve: where it is `1 - done` along,
        // as zui's `Transition` turns round.
        let back = FOLD_MOTION.easing.invert(1.0 - done);
        let elapsed = FOLD.mul_f32(back.clamp(0.0, 1.0));
        Self {
            started: now.checked_sub(elapsed).unwrap_or(now),
        }
    }
}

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
    fn fold_progress_eases_out_from_zero_to_one_over_fold() {
        assert!(fold_progress(Duration::ZERO).abs() < f32::EPSILON);
        let quarter = fold_progress(FOLD / 4);
        let half = fold_progress(FOLD / 2);
        assert!(quarter > 0.25 && half > 0.5, "eases out: {quarter} {half}");
        assert!(half > quarter);
        assert!((fold_progress(FOLD) - 1.0).abs() < f32::EPSILON);
        assert!((fold_progress(FOLD * 3) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn opening_and_closing_mirror_each_other_on_one_curve() {
        let t0 = Instant::now();
        let motion = FoldMotion::starting(t0);
        for ms in (0..=180).step_by(10) {
            let now = t0 + Duration::from_millis(ms);
            let opening = motion.between(0.0, 1.0, now);
            let closing = motion.between(1.0, 0.0, now);
            assert!((opening + closing - 1.0).abs() < 1e-6, "{ms} ms");
            assert!((opening - fold_progress(Duration::from_millis(ms))).abs() < 1e-6);
        }
    }

    #[test]
    fn a_fold_runs_for_exactly_fold_either_way() {
        let t0 = Instant::now();
        let motion = FoldMotion::starting(t0);
        assert!(motion.running(t0));
        assert!(motion.running(t0 + FOLD - Duration::from_millis(1)));
        assert!(!motion.running(t0 + FOLD));
        assert!((motion.between(90.0, 0.0, t0 + FOLD)).abs() < f32::EPSILON);
        assert!((motion.between(0.0, 90.0, t0 + FOLD) - 90.0).abs() < f32::EPSILON);
        assert!(motion.between(0.0, 90.0, t0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_fold_turned_back_goes_back_from_where_it_got_to() {
        let t0 = Instant::now();
        let motion = FoldMotion::starting(t0);
        for ms in (0..=160).step_by(10) {
            let at = t0 + Duration::from_millis(ms);
            let back = motion.reversed(at);
            let (done, undone) = (motion.progress(at), back.progress(at));
            assert!(
                (done + undone - 1.0).abs() < 1e-3,
                "{ms} ms: {done} {undone}"
            );
            let later = back.progress(at + Duration::from_millis(5));
            assert!(later >= undone, "{ms} ms: it keeps going back");
            assert!(!back.running(at + FOLD), "{ms} ms: over within FOLD");
            assert!((back.progress(at + FOLD) - 1.0).abs() < f32::EPSILON);
        }
        let fresh = motion.reversed(t0);
        assert!(
            !fresh.running(t0),
            "turned back before it moved: nothing to go"
        );
        let over = motion.reversed(t0 + FOLD);
        assert!(
            over.progress(t0 + FOLD).abs() < 1e-6,
            "turned back once over: all the way"
        );
        assert!(over.running(t0 + FOLD));
    }

    #[test]
    fn a_jump_flash_holds_one_fold_then_fades_out_over_one_more() {
        assert_eq!(JUMP_FLASH, FOLD * 2);
        assert!((jump_flash_strength(Duration::ZERO) - 1.0).abs() < f32::EPSILON);
        let held = FOLD - Duration::from_millis(1);
        assert!((jump_flash_strength(held) - 1.0).abs() < f32::EPSILON);
        let mut last = 1.0;
        for ms in (0..=150).step_by(10) {
            let strength = jump_flash_strength(FOLD + Duration::from_millis(ms));
            assert!(strength <= last, "only fades: {ms} ms");
            assert!((0.0..=1.0).contains(&strength));
            last = strength;
        }
        let midway = jump_flash_strength(FOLD + FOLD / 2);
        assert!(midway > 0.0 && midway < 1.0, "{midway}");
        assert!(jump_flash_strength(JUMP_FLASH).abs() < f32::EPSILON);
        assert!(jump_flash_strength(JUMP_FLASH * 4).abs() < f32::EPSILON);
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
