//! The copy buttons drawn this frame, and the one that copied last.
//!
//! A panel that draws a [`crate::components::CopyButton`] records it
//! ([`App::add_copy_button`]) with the text it copies. A press on one is
//! taken before anything else in the panel (`mouse.rs`, `press_panel`), so
//! a copy button on a heading copies without folding the heading, and on
//! a row without opening the row. The press queues the text for the
//! clipboard and stamps the button as copied at once, so it shows `✓`
//! straight away, until [`COPIED_FLASH`] has passed; the tick then asks
//! for one more frame so it reverts ([`App::expire_copied`]).
//!
//! Invariants:
//! - The buttons are recorded afresh each frame ([`App::begin_copy_frame`]),
//!   and one something was drawn over (a menu, a notice) is forgotten
//!   ([`App::drop_covered_copy_buttons`]), so that takes the click.
//! - A button in a panel the front end paints itself (the desktop's side
//!   panels) is released before those rows are left blank
//!   ([`App::release_copy_buttons`]): it stays while its cells stay
//!   blank, and is forgotten once anything is drawn over the blank.
//!   Without that, every such button reads as covered and its click
//!   falls through to the heading under it.
//! - At most one button shows that it copied: the last one pressed.

use super::{contains, App, InfoSection};
use crate::components::CODE_COPY;
use crate::design::COPIED_FLASH;
use crate::view::chat::RowCopied;
use crate::Theme;
use ratatui::buffer::{Buffer, Cell, CellDiffOption};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use std::time::Instant;

/// Which copy button: the same one from frame to frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyKey {
    /// The one on a channel INFO section's heading
    ChannelInfo(InfoSection),
    /// The LOG tab's, which copies the whole run log
    RunLog,
    /// The one on the `OUTPUT` heading of a merge over the chat, which
    /// copies its run's output as it came, built when pressed
    RunOutput,
    /// A code block's or a boot console's in the chat, by the chat line
    /// it is drawn on
    ChatCode(usize),
    /// A code block's in the desktop's native chat: its block and the
    /// element in it
    NativeCode(u64, usize),
    /// One drawn in a block's rows in the desktop's native chat, such as
    /// a boot console's on its header: its block and its index in the
    /// block's `ChatBlock::copies`
    NativeRow(u64, usize),
}

/// A copy button drawn this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopySpot {
    /// Where it was drawn, one row
    pub area: Rect,
    /// Which button it is
    pub key: CopyKey,
    /// What it copies; for [`CopyKey::RunOutput`], whose text is too
    /// long to build each frame, nothing until it is pressed
    pub text: String,
    /// What that is, for the notice once it is copied
    pub what: &'static str,
    /// What it wrote, to tell whether something was drawn over it
    pub drawn: String,
    /// Its cells were left blank for a front end that paints the panel
    /// itself ([`App::release_copy_buttons`]); it is still on screen
    /// while they stay blank
    pub released: bool,
}

impl CopySpot {
    /// The cells of its row, left to right.
    fn cells<'a>(&self, buffer: &'a Buffer) -> impl Iterator<Item = Option<&'a Cell>> {
        let (area, y) = (self.area, self.area.y);
        (area.x..area.x.saturating_add(area.width)).map(move |x| buffer.cell((x, y)))
    }

    /// Whether `buffer` still reads what it wrote.
    fn reads_drawn(&self, buffer: &Buffer) -> bool {
        let shown: String = self.cells(buffer).flatten().map(Cell::symbol).collect();
        shown == self.drawn
    }

    /// Whether every one of its cells in `buffer` is still the blank a
    /// hosted panel leaves, so nothing was drawn over it.
    fn lies_blank(&self, buffer: &Buffer) -> bool {
        let mut blank = Cell::default();
        blank.set_diff_option(CellDiffOption::Skip);
        self.cells(buffer).all(|cell| cell == Some(&blank))
    }

    /// Whether it is still on screen in `buffer`, the frame drawn.
    fn is_shown(&self, buffer: &Buffer) -> bool {
        if self.released {
            self.lies_blank(buffer)
        } else {
            self.reads_drawn(buffer)
        }
    }
}

/// The copy buttons on screen and the last copy.
#[derive(Debug, Default)]
pub(crate) struct CopyButtons {
    spots: Vec<CopySpot>,
    copied: Option<(CopyKey, Instant)>,
}

impl CopyButtons {
    /// Whether `key` copied less than [`COPIED_FLASH`] before `now`.
    fn copied_at(&self, key: CopyKey, now: Instant) -> bool {
        self.copied.is_some_and(|(at, when)| {
            at == key && now.saturating_duration_since(when) < COPIED_FLASH
        })
    }

    /// Forget a copy whose flash is over at `now`; whether one was.
    fn expire(&mut self, now: Instant) -> bool {
        let over = self
            .copied
            .is_some_and(|(_, when)| now.saturating_duration_since(when) >= COPIED_FLASH);
        if over {
            self.copied = None;
        }
        over
    }
}

impl App {
    /// Start recording this frame's copy buttons.
    pub(crate) fn begin_copy_frame(&mut self) {
        self.select.copy_buttons.spots.clear();
    }

    /// Record a copy button drawn this frame.
    pub(crate) fn add_copy_button(&mut self, spot: CopySpot) {
        self.select.copy_buttons.spots.push(spot);
    }

    /// Mark the copy buttons drawn inside `rows`, a hosted panel's rows
    /// about to be left blank, as released: from then on they are on
    /// screen while their cells stay blank, as the front end paints the
    /// panel. Called before `rows` are blanked in `buffer`.
    pub(crate) fn release_copy_buttons(&mut self, rows: Rect, buffer: &Buffer) {
        for spot in &mut self.select.copy_buttons.spots {
            let inside = rows.intersection(spot.area) == spot.area;
            if inside && !spot.released && spot.reads_drawn(buffer) {
                spot.released = true;
            }
        }
    }

    /// Forget the copy buttons something was drawn over this frame.
    pub(crate) fn drop_covered_copy_buttons(&mut self, buffer: &Buffer) {
        self.select
            .copy_buttons
            .spots
            .retain(|spot| spot.is_shown(buffer));
    }

    /// The copy button drawn at a screen cell last frame.
    pub(in crate::app) fn copy_button_at(&self, column: u16, row: u16) -> Option<&CopySpot> {
        (self.select.copy_buttons.spots.iter()).find(|spot| contains(Some(spot.area), column, row))
    }

    /// Copy what the button at a screen cell copies, and show at once
    /// that it did. Returns whether a button was there.
    pub(in crate::app) fn press_copy_button(&mut self, column: u16, row: u16) -> bool {
        let Some(spot) = self.copy_button_at(column, row).cloned() else {
            return false;
        };
        let text = match spot.key {
            CopyKey::RunOutput => self.merge_entry_output_text(),
            _ => Some(spot.text),
        };
        let Some(text) = text else {
            return true;
        };
        self.select.copy_pending_text = Some(text);
        self.select.copy_label = Some(spot.what.to_owned());
        self.stamp_copied(spot.key);
        true
    }

    /// Show that `key` copied, from now.
    pub(in crate::app) fn stamp_copied(&mut self, key: CopyKey) {
        self.select.copy_buttons.copied = Some((key, Instant::now()));
        self.ticks.redraw = true;
    }

    /// Whether copy button `key` copied a moment ago, and shows `✓`.
    #[must_use]
    pub(crate) fn copied_recently(&self, key: CopyKey) -> bool {
        self.select.copy_buttons.copied_at(key, Instant::now())
    }

    /// The native chat's code block whose copy button shows it copied:
    /// its block and element.
    #[must_use]
    pub(crate) fn copied_native_code(&self) -> Option<(u64, usize)> {
        let buttons = &self.select.copy_buttons;
        match buttons.copied {
            Some((key @ CopyKey::NativeCode(block, element), _))
                if buttons.copied_at(key, Instant::now()) =>
            {
                Some((block, element))
            }
            _ => None,
        }
    }

    /// The native chat's row copy button that shows it copied, with the
    /// button as the grid draws it copied in `theme`.
    #[must_use]
    pub(crate) fn copied_native_row(&self, theme: &Theme) -> Option<RowCopied> {
        let buttons = &self.select.copy_buttons;
        let Some((key @ CopyKey::NativeRow(block, index), _)) = buttons.copied else {
            return None;
        };
        if !buttons.copied_at(key, Instant::now()) {
            return None;
        }
        let button = CODE_COPY.with_copied(true);
        let span = button.span(theme, self.host_icons(), Style::default());
        Some(RowCopied {
            block,
            index,
            button: Line::from(span),
        })
    }

    /// Whether a copy button shows it copied, so ticks keep coming until
    /// it reverts.
    #[must_use]
    pub(crate) const fn copy_flashing(&self) -> bool {
        self.select.copy_buttons.copied.is_some()
    }

    /// Let a copy button whose flash is over revert, drawing once more.
    pub(in crate::app) fn expire_copied(&mut self) {
        if self.select.copy_buttons.expire(Instant::now()) {
            self.ticks.redraw = true;
        }
    }

    /// Move the last copy `by` into the past, as if that long went by,
    /// so a test sees the check revert without waiting.
    #[doc(hidden)]
    pub fn age_copied(&mut self, by: std::time::Duration) {
        if let Some((_, when)) = &mut self.select.copy_buttons.copied {
            *when = when.checked_sub(by).unwrap_or(*when);
        }
    }

    /// The copy buttons drawn last frame.
    #[cfg(test)]
    pub(crate) fn copy_spots(&self) -> &[CopySpot] {
        &self.select.copy_buttons.spots
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_copy_shows_until_the_flash_is_over() {
        let now = Instant::now();
        let mut buttons = CopyButtons {
            copied: Some((CopyKey::RunLog, now)),
            ..CopyButtons::default()
        };
        assert!(buttons.copied_at(CopyKey::RunLog, now));
        assert!(!buttons.copied_at(CopyKey::ChannelInfo(InfoSection::Channel), now));
        assert!(!buttons.expire(now + COPIED_FLASH / 2));
        assert!(buttons.copied_at(CopyKey::RunLog, now + COPIED_FLASH / 2));
        assert!(buttons.expire(now + COPIED_FLASH + Duration::from_millis(1)));
        assert!(!buttons.copied_at(CopyKey::RunLog, now));
    }

    #[test]
    fn a_released_button_stays_while_its_cells_stay_blank() {
        let area = Rect::new(2, 0, 3, 1);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 1));
        buffer.set_string(2, 0, " ⧉ ", Style::default());
        let mut spot = CopySpot {
            area,
            key: CopyKey::ChannelInfo(InfoSection::Channel),
            text: "#zode".to_owned(),
            what: "the channel's name",
            drawn: " ⧉ ".to_owned(),
            released: false,
        };
        assert!(spot.is_shown(&buffer), "as drawn");
        for x in area.x..area.right() {
            let cell = &mut buffer[(x, 0)];
            cell.reset();
            cell.set_diff_option(CellDiffOption::Skip);
        }
        assert!(!spot.is_shown(&buffer), "blank, not released: covered");
        spot.released = true;
        assert!(spot.is_shown(&buffer), "blank and released: on screen");
        buffer.set_string(3, 0, "m", Style::default());
        assert!(!spot.is_shown(&buffer), "a menu drawn over it");
    }
}
