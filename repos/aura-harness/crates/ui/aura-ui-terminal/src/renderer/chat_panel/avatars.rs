//! The avatar beside the header of each group of messages from one
//! author: a box of whole cells in the gutter left of the chat's text
//! column, its top on the header's row and its bottom on the row under
//! it, in the theme's border glyphs, empty for now.
//!
//! ```text
//! ╭──╮  RUS384 12:58 PM
//! ╰──╯  Fixed the parser and pushed it.
//! ```

use crate::Theme;
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// Columns the avatar's box takes: four cells by two rows is as near a
/// square as whole cells get, a cell being about twice as tall as wide.
pub(super) const AVATAR_COLUMNS: u16 = 4;

/// Which row of an avatar's box a row of the chat is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AvatarRow {
    /// The box's top, on the header's row
    Top,
    /// The box's bottom, on the row under the header
    Bottom,
}

impl AvatarRow {
    /// The avatar row of row `offset` of a headed block `len` rows long;
    /// `None` past the box or in a block too short for it.
    pub(super) const fn at(offset: usize, len: usize) -> Option<Self> {
        match offset {
            _ if len < 2 => None,
            0 => Some(Self::Top),
            1 => Some(Self::Bottom),
            _ => None,
        }
    }
}

/// Draw the avatars on `rows` (counted from `column`'s top) in the
/// `gutter` columns left of `column`, the chat's text column. Nothing is
/// drawn when the gutter is too narrow to hold a box and a blank.
pub(super) fn paint_avatars(
    buffer: &mut Buffer,
    (column, gutter): (Rect, u16),
    rows: &[(usize, AvatarRow)],
    theme: &Theme,
) {
    if gutter <= AVATAR_COLUMNS || column.x < gutter {
        return;
    }
    let border = Style::default().fg(theme.colors.faint);
    let symbols = ratatui::widgets::BorderType::border_symbols(theme.border_style.to_border_type());
    let left = column.x - gutter;
    for &(row, edge) in rows {
        let Ok(offset) = u16::try_from(row) else {
            continue;
        };
        let y = column.y.saturating_add(offset);
        let (start, middle, end) = match edge {
            AvatarRow::Top => (symbols.top_left, symbols.horizontal_top, symbols.top_right),
            AvatarRow::Bottom => (
                symbols.bottom_left,
                symbols.horizontal_bottom,
                symbols.bottom_right,
            ),
        };
        for x in 0..AVATAR_COLUMNS {
            let symbol = match x {
                0 => start,
                x if x + 1 == AVATAR_COLUMNS => end,
                _ => middle,
            };
            if let Some(cell) = buffer.cell_mut((left + x, y)) {
                cell.set_symbol(symbol).set_style(border);
            }
        }
    }
}
