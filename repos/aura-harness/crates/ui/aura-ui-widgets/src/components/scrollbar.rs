//! The scrollbar: one look for every list that scrolls, a panel's, a
//! popup card's and a dialog's. Its thumb is a heavy line in a column
//! of cells, as long as the share of the list that shows and placed as
//! far down as the list is scrolled; under it, where the owner wants
//! one, a light track. Both are display list lines painted by the cell
//! painter, merged into what the column holds, so a thumb over a
//! border's `│` reads `┃`. Each owner gives its own colours.

use crate::zui_look::{cells, TermColors};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use zui::paint::{DisplayList, Item};
use zui::style::{Border, Sides};

/// A scrollbar's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollbarLook {
    /// The track's line down the whole column; `None` draws none
    pub track: Option<Color>,
    /// The thumb's heavy line
    pub thumb: Color,
}

/// Where a scrollbar's thumb is on a track `track` rows long: its first
/// row and how many rows it takes, for a list of `total` rows, `visible`
/// of them on screen from `first` on. The thumb is as long as the share
/// of the rows that shows, reaching the bottom when the last row is on
/// screen, rounded to the nearest row and never shorter than one.
#[must_use]
pub fn thumb(track: u16, (total, visible, first): (usize, usize, usize)) -> (u16, u16) {
    let track = f64::from(track);
    let to_f64 = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let positions = total.saturating_sub(visible) + 1;
    let viewport = to_f64(visible);
    let max_position = to_f64(positions.saturating_sub(1));
    let start = to_f64(first).clamp(0.0, max_position);
    let whole = max_position + viewport;
    let from = (start * track / whole).round().clamp(0.0, track - 1.0);
    let to = ((start + viewport) * track / whole)
        .round()
        .clamp(0.0, track);
    // In 0..=track after the clamps, which fits a u16.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (from, to) = (from as u16, to as u16);
    (from, to.saturating_sub(from).max(1))
}

/// Draw a scrollbar on `column`: the track, when `look` has one, and the
/// thumb `(start, length)` rows from its top.
pub fn draw_scrollbar(
    buf: &mut Buffer,
    column: Rect,
    (start, length): (u16, u16),
    look: ScrollbarLook,
) {
    let mut colors = TermColors::default();
    let mut list = DisplayList::default();
    let line = |rows: (u16, u16), width: f32, color| Item::Rect {
        rect: zui::Rect::new(0.0, f32::from(rows.0), 1.0, f32::from(rows.1)),
        fill: None,
        border: Some(Border {
            width,
            color,
            sides: Sides::LEFT,
        }),
        radius: 0.0,
        shadow: None,
    };
    if let Some(track) = look.track {
        let color = colors.color(track);
        list.items.push(line((0, column.height), 1.0, color));
    }
    let length = length.min(column.height.saturating_sub(start));
    let color = colors.color(look.thumb);
    list.items.push(line((start, length), 2.0, color));
    cells::paint_in(&list, buf, column, &colors);
}

/// Draw the scrollbar of a list of `total` rows, `visible` of them shown
/// from `first` on, on `column`, while the list is longer than it shows.
pub fn draw_list_scrollbar(
    buf: &mut Buffer,
    column: Rect,
    (total, visible, first): (usize, usize, usize),
    look: ScrollbarLook,
) {
    if total <= visible || column.height == 0 || column.width == 0 {
        return;
    }
    let at = thumb(column.height, (total, visible, first));
    draw_scrollbar(buf, column, at, look);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget};

    #[test]
    fn the_thumb_shares_the_track_as_the_rows_on_screen_share_the_list() {
        assert_eq!(thumb(10, (20, 10, 0)), (0, 5));
        assert_eq!(thumb(10, (20, 10, 10)), (5, 5), "at the bottom at the end");
        assert_eq!(
            thumb(10, (1000, 10, 500)),
            (5, 1),
            "never shorter than a row"
        );
    }

    /// The terminal's scrollbar widget, as the popup and the dialog drew
    /// theirs, on `column` of `buf`.
    fn widget(buf: &mut Buffer, column: Rect, list: (usize, usize, usize), look: ScrollbarLook) {
        let (total, visible, first) = list;
        let mut state = ScrollbarState::new(total - visible + 1)
            .position(first)
            .viewport_content_length(visible);
        let mut bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("┃")
            .thumb_style(look.thumb);
        if let Some(track) = look.track {
            bar = bar.track_symbol(Some("│")).track_style(track);
        }
        bar.render(column, buf, &mut state);
    }

    #[test]
    fn the_thumb_lies_where_the_terminals_scrollbar_put_it() {
        let column = Rect::new(2, 1, 1, 9);
        for look in [
            ScrollbarLook {
                track: None,
                thumb: Color::Gray,
            },
            ScrollbarLook {
                track: Some(Color::DarkGray),
                thumb: Color::White,
            },
        ] {
            for list in [
                (20, 9, 0),
                (20, 9, 5),
                (20, 9, 11),
                (100, 9, 47),
                (10, 9, 1),
            ] {
                let mut want = Buffer::empty(Rect::new(0, 0, 4, 11));
                let mut got = want.clone();
                widget(&mut want, column, list, look);
                draw_list_scrollbar(&mut got, column, list, look);
                assert_eq!(got, want, "{list:?} {look:?}");
            }
        }
    }
}
