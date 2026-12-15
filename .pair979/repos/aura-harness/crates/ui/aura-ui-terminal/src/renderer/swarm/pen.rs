//! Writing SWARM's graph canvas into the grid: canvas cells to screen
//! cells inside the area it is drawn in, cut where the area ends, and
//! text that keeps its wide characters whole.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Where the canvas is drawn: the screen area, and the canvas cell at
/// its top left, which may be left of or above the canvas.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pen {
    pub area: Rect,
    pub origin: (i32, i32),
}

impl Pen {
    /// The screen cell of canvas cell `(x, y)`, when it is in the area.
    pub(super) fn screen(self, (x, y): (u16, u16)) -> Option<(u16, u16)> {
        let shift = |at: u16, origin: i32, start: u16| {
            u16::try_from(i64::from(at) - i64::from(origin) + i64::from(start)).ok()
        };
        let column = shift(x, self.origin.0, self.area.x)?;
        let row = shift(y, self.origin.1, self.area.y)?;
        let inside = (self.area.x..self.area.right()).contains(&column)
            && (self.area.y..self.area.bottom()).contains(&row);
        inside.then_some((column, row))
    }

    /// The screen cells of the canvas rectangle `rect` inside the area.
    pub(super) fn screen_rect(self, rect: Rect) -> Option<Rect> {
        let shift =
            |at: u16, origin: i32, start: u16| i64::from(at) - i64::from(origin) + i64::from(start);
        let left = shift(rect.x, self.origin.0, self.area.x).max(i64::from(self.area.x));
        let top = shift(rect.y, self.origin.1, self.area.y).max(i64::from(self.area.y));
        let right =
            shift(rect.right(), self.origin.0, self.area.x).min(i64::from(self.area.right()));
        let bottom =
            shift(rect.bottom(), self.origin.1, self.area.y).min(i64::from(self.area.bottom()));
        if right <= left || bottom <= top {
            return None;
        }
        let cell = |value: i64| u16::try_from(value).unwrap_or(u16::MAX);
        Some(Rect::new(
            cell(left),
            cell(top),
            cell(right - left),
            cell(bottom - top),
        ))
    }

    /// Put `symbol` at canvas cell `at`, when it is on screen.
    pub(super) fn put(self, buf: &mut Buffer, at: (u16, u16), symbol: &str, style: Style) {
        if let Some((column, row)) = self.screen(at) {
            aura_ui_widgets::zui_look::cell_lines::plot(buf, (column, row), symbol, style);
        }
    }

    /// Write `text` from canvas cell `at` on, at most `room` columns, each
    /// character whole and only where it is on screen. Returns the
    /// columns it took.
    pub(super) fn write(
        self,
        buf: &mut Buffer,
        (x, y): (u16, u16),
        (text, room): (&str, u16),
        style: Style,
    ) -> u16 {
        let mut used = 0u16;
        let mut symbol = [0u8; 4];
        for c in text.chars() {
            let width = u16::try_from(c.width().unwrap_or(0)).unwrap_or(0);
            if width == 0 {
                continue;
            }
            if used + width > room {
                break;
            }
            let start = x.saturating_add(used);
            let end = start.saturating_add(width - 1);
            if let (Some((column, row)), Some(_)) = (self.screen((start, y)), self.screen((end, y)))
            {
                let text = c.encode_utf8(&mut symbol);
                buf.set_stringn(column, row, text, usize::from(width), style);
            }
            used += width;
        }
        used
    }
}

/// `text` cut to `room` columns, ending in `…` when it was cut.
pub(super) fn fit(text: &str, room: u16) -> String {
    let room = usize::from(room);
    if text.width() <= room {
        return text.to_owned();
    }
    if room == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let width = c.width().unwrap_or(0);
        if used + width > room - 1 {
            break;
        }
        out.push(c);
        used += width;
    }
    out.push('…');
    out
}

/// Columns `text` takes.
pub(super) fn columns(text: &str) -> u16 {
    u16::try_from(text.width()).unwrap_or(u16::MAX)
}
