//! The avatar beside the header of each group of messages from one
//! author: four cells by two rows in the gutter left of the chat's text
//! column, its top on the header's row and its bottom on the row under
//! it. It is the author's rule trace (`docs/generative-avatars.md`)
//! pooled to 4 by 4, each cell a `▀` half block: the pooled pixel above
//! is its foreground and the one below its background, in the theme's
//! grays.
//!
//! ```text
//! ▀▀▀▀  RUS384 12:58 PM
//! ▀▀▀▀  Fixed the parser and pushed it.
//! ```

use crate::Theme;
use aura_ui::avatar::{Avatar, Shade, Tier, POOLED};
use ratatui::{buffer::Buffer, layout::Rect, style::Color, style::Style};

/// Columns the avatar takes: four cells by two rows is as near a square
/// as whole cells get, a cell being about twice as tall as wide, and
/// holds the pooled 4 by 4 grid as half blocks.
pub(super) const AVATAR_COLUMNS: u16 = 4;

/// The upper half block: its foreground the top half, its background
/// the bottom.
const HALF_BLOCK: &str = "\u{2580}";

/// Which row of an avatar a row of the chat is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AvatarRow {
    /// The top, on the header's row: pooled rows 0 and 1
    Top,
    /// The bottom, on the row under the header: pooled rows 2 and 3
    Bottom,
}

/// A row of the chat beside an avatar: which row of it, and whose.
pub(crate) type AvatarSlice = (AvatarRow, Avatar);

impl AvatarRow {
    /// The avatar row of row `offset` of a headed block `len` rows long;
    /// `None` past the avatar or in a block too short for it.
    pub(super) const fn at(offset: usize, len: usize) -> Option<Self> {
        match offset {
            _ if len < 2 => None,
            0 => Some(Self::Top),
            1 => Some(Self::Bottom),
            _ => None,
        }
    }

    /// The pooled grid's row the cells' upper halves show.
    const fn upper(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Bottom => 2,
        }
    }
}

/// The theme's color of `shade`, the gray of the same name.
pub(crate) const fn shade_color(shade: Shade, theme: &Theme) -> Color {
    match shade {
        Shade::Background => theme.colors.background,
        Shade::Surface => theme.colors.surface,
        Shade::Faint => theme.colors.faint,
        Shade::Muted => theme.colors.muted,
        Shade::Text => theme.colors.text,
    }
}

/// The style of cell `x` of `row` of `avatar`: the upper pooled pixel as
/// the foreground, the lower as the background.
fn cell_style(avatar: &Avatar, (row, x): (AvatarRow, usize), theme: &Theme) -> Style {
    let pooled = avatar.pooled();
    let tier = |y: usize| {
        let tier = pooled.get(y).and_then(|line| line.get(x)).copied();
        shade_color(avatar.shade(tier.unwrap_or(Tier::Ground)), theme)
    };
    let upper = row.upper();
    Style::default().fg(tier(upper)).bg(tier(upper + 1))
}

/// Draw the avatars on `rows` (counted from `column`'s top) in the
/// `gutter` columns left of `column`, the chat's text column. Nothing is
/// drawn when the gutter is too narrow to hold an avatar and a blank.
pub(crate) fn paint_avatars(
    buffer: &mut Buffer,
    (column, gutter): (Rect, u16),
    rows: &[(usize, AvatarSlice)],
    theme: &Theme,
) {
    if gutter <= AVATAR_COLUMNS || column.x < gutter {
        return;
    }
    let left = column.x - gutter;
    for &(row, (edge, avatar)) in rows {
        let Ok(offset) = u16::try_from(row) else {
            continue;
        };
        let y = column.y.saturating_add(offset);
        for (x, cell_x) in (0..POOLED).zip(left..left + AVATAR_COLUMNS) {
            let style = cell_style(&avatar, (edge, x), theme);
            if let Some(cell) = buffer.cell_mut((cell_x, y)) {
                cell.set_symbol(HALF_BLOCK).set_style(style);
            }
        }
    }
}
