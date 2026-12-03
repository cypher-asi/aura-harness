//! The list drawers above the chat's input: the to-do drawer and the
//! queued-messages panel, drawn the same way.
//!
//! ```text
//! │  ⬢ 3 active · 2 done              +4 more  ⤢  —  │
//! │ ◐ Fix the redirect                               │
//! │   FEN6 · working 4m                              │
//! │ ☐ Run the tests                                  │
//! │   Pending                                        │
//! ```
//!
//! A header row: a faint mark and a count at the left, then at the right
//! `+N more` while items are left out (a click expands the drawer, up to
//! [`MAX_LOADED_ROWS`] rows), and the drawer's buttons. Under it the
//! items, two rows each: the first
//! in the item's own style (`list_primary` unless its state has a color of
//! its own), the second a muted detail under its text. The item under the
//! pointer, or the one the keyboard is on, fills both rows with the
//! hover or selection color, as MEMBERS does. Expanded, a `Show less` row
//! ([`show_less_line`]) under the items takes the drawer back to its
//! first view.
//!
//! Each drawer says what its items are and does what a click asks; the
//! drawing and the hit areas are this module's.

use super::chrome::PAD_SIDE;
use super::text::display_width;
use crate::components::{icon_lead, StatusIcon};
use crate::Theme;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// Rows an item takes: its first line, then its detail.
pub(crate) const ITEM_ROWS: usize = 2;

/// Most rows a drawer takes once `+N more` expanded it, its `Show less`
/// row included, so the chat above stays usable.
pub(crate) const MAX_LOADED_ROWS: usize = 20;

/// What the row that takes an expanded drawer back to its first view
/// says.
pub(crate) const SHOW_LESS: &str = "Show less";

/// What `+N more` reads in a header.
pub(crate) fn more_label(hidden: usize) -> String {
    format!("+{hidden} more")
}

/// `Show less`, in the column where the items' text starts, `muted` as
/// `+N more` is and `foreground` under the pointer.
pub(crate) fn show_less_line(hovered: bool, theme: &Theme) -> Line<'static> {
    let color = if hovered {
        theme.colors.foreground
    } else {
        theme.colors.muted
    };
    let mut spans = icon_lead(StatusIcon::new("", color), Style::default());
    spans.push(Span::styled(SHOW_LESS, Style::default().fg(color)));
    Line::from(spans)
}

/// A drawer's header: its lead (mark and counts) at the left; at the
/// right `+N more` when `more` is set, then each button, a space apart,
/// and the closing pad.
pub(crate) struct Header<'a> {
    pub(crate) lead: Vec<Span<'static>>,
    /// Items left to load, and whether the pointer is on `+N more`
    pub(crate) more: Option<(usize, bool)>,
    /// Glyph and color of each button, left to right
    pub(crate) buttons: &'a [(&'static str, Color)],
}

/// Where a header's clickable parts went, in columns from its start.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct HeaderCells {
    /// `+N more`'s first column and width
    pub(crate) more: Option<(u16, u16)>,
    /// Each button's column
    pub(crate) buttons: Vec<u16>,
}

impl Header<'_> {
    /// The header's line, `width` columns wide, and where its parts are.
    pub(crate) fn line(self, width: u16, theme: &Theme) -> (Line<'static>, HeaderCells) {
        let pad = " ".repeat(usize::from(PAD_SIDE));
        let more = self.more.map(|(hidden, hovered)| {
            let color = if hovered {
                theme.colors.foreground
            } else {
                theme.colors.muted
            };
            (more_label(hidden), color)
        });
        let tail: usize = more.as_ref().map_or(0, |(text, _)| display_width(text) + 2)
            + self
                .buttons
                .iter()
                .map(|(glyph, _)| display_width(glyph) + 1)
                .sum::<usize>()
            + pad.len().saturating_sub(1);
        let mut spans = self.lead;
        let used = used(&spans);
        let fill = usize::from(width).saturating_sub(used + tail);
        spans.push(Span::raw(" ".repeat(fill)));
        let mut cells = HeaderCells::default();
        let mut at = used + fill;
        if let Some((text, color)) = more {
            let w = display_width(&text);
            cells.more = Some((column(at), column(w)));
            spans.push(Span::styled(text, Style::default().fg(color)));
            spans.push(Span::raw("  "));
            at += w + 2;
        }
        for (i, (glyph, color)) in self.buttons.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
                at += 1;
            }
            cells.buttons.push(column(at));
            spans.push(Span::styled(*glyph, Style::default().fg(*color)));
            at += display_width(glyph);
        }
        spans.push(Span::raw(pad));
        (Line::from(spans), cells)
    }
}

/// The header's columns `(x, width)` on `header`'s row, as a cell.
pub(crate) fn cell_at(header: Rect, (x, width): (u16, u16)) -> Rect {
    Rect {
        x: header.x + x,
        width,
        ..header
    }
}

/// Columns `spans` take.
pub(crate) fn used(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| display_width(&span.content)).sum()
}

fn column(at: usize) -> u16 {
    u16::try_from(at).unwrap_or(u16::MAX)
}

/// Draw an item's `first` row and its `detail` row on `area`'s rows
/// from its top, those that fit above `bottom`, both on the item's
/// background. Returns where it went: `None` when nothing of it fit.
pub(crate) fn draw_item(
    frame: &mut Frame,
    area: Rect,
    (first, detail): (Line<'static>, Line<'static>),
    bg: Option<Color>,
    bottom: u16,
) -> Option<Rect> {
    let mut y = area.y;
    for line in [first, detail] {
        if y >= bottom {
            break;
        }
        let row = Rect {
            y,
            height: 1,
            ..area
        };
        let paragraph = Paragraph::new(line);
        let paragraph = match bg {
            Some(bg) => paragraph.style(Style::default().bg(bg)),
            None => paragraph,
        };
        frame.render_widget(paragraph, row);
        y += 1;
    }
    (y > area.y).then(|| Rect {
        height: y - area.y,
        ..area
    })
}

#[cfg(test)]
mod tests;
