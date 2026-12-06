//! Where the chat's and the terminal's text sits in the panel's body.

use crate::renderer::chrome::{body_block, pad_sides};
use crate::Theme;
use ratatui::layout::Rect;

/// The columns of `rows` the chat's text takes in the chat `panel`: its
/// side padding, width cap and centering. A view over the chat with no
/// avatars (a plan, a programmed agent's panel) sits there, so its text
/// is inset as far as an agent's chat and does not move sideways when it
/// opens over the chat.
pub(in crate::renderer) fn chat_text_column(
    panel: Rect,
    rows: Rect,
    hosted: bool,
    theme: &Theme,
) -> Rect {
    let inner = body_block(hosted, theme).inner(panel);
    let column = terminal_text_area(inner, false);
    Rect {
        x: column.x,
        width: column.width,
        ..rows
    }
}

/// The text area of the chat and the terminal in `area`, the body's rows.
/// The terminal keeps to the panel's side
/// padding, so output starts at the top left like a terminal's; the chat
/// is inset as far, or a column on a narrow panel, stops at
/// [`MAX_CHAT_WIDTH`] columns so long lines stay readable, then gives up
/// [`CHAT_NARROW_PERCENT`] of that width and sits centered, with equal
/// padding on both sides.
pub(in crate::renderer) fn terminal_text_area(area: Rect, terminal: bool) -> Rect {
    if terminal {
        return pad_sides(area);
    }
    let inset = chat_inset(area.width);
    let base = area.width.saturating_sub(inset * 2).min(MAX_CHAT_WIDTH);
    let width = narrowed(base);
    // Center the narrowed text so the blank space on either side matches.
    let left = (area.width - width) / 2;
    Rect {
        x: area.x.saturating_add(left),
        width,
        ..area
    }
}

/// Widest the chat's text runs, in columns, before [`CHAT_NARROW_PERCENT`]
/// is taken off.
const MAX_CHAT_WIDTH: u16 = 110;

/// Share of the chat's text width, in percent, given up to extra padding
/// split evenly on both sides.
const CHAT_NARROW_PERCENT: u32 = 17;

/// `width` less [`CHAT_NARROW_PERCENT`], rounded to the nearest column.
fn narrowed(width: u16) -> u16 {
    let kept = (u32::from(width) * (100 - CHAT_NARROW_PERCENT) + 50) / 100;
    u16::try_from(kept).unwrap_or(width)
}

/// Columns of blank space on each side of the chat: two, or one on narrow
/// panels where every column of text counts.
const fn chat_inset(width: u16) -> u16 {
    if width < 40 {
        1
    } else {
        2
    }
}

/// Narrowest the chat's text runs, in columns, after the avatar gutter
/// is taken off its left; a narrower column keeps no gutter.
const MIN_CHAT_TEXT: u16 = 30;

/// The column the chat's text is laid out in, inside `padded`, and the
/// columns of gutter left of it for the avatars beside each group's
/// header: the gutter comes off the column's left, so every row (steps
/// and diffs too) is laid out as narrow as it is drawn, and a front end
/// that draws the chat itself paints its avatars in the same gutter.
pub(in crate::renderer) const fn chat_column(padded: Rect) -> (Rect, u16) {
    let gutter = crate::view::chat::AVATAR_GUTTER;
    if padded.width.saturating_sub(gutter) < MIN_CHAT_TEXT {
        return (padded, 0);
    }
    let column = Rect {
        x: padded.x.saturating_add(gutter),
        width: padded.width - gutter,
        ..padded
    };
    (column, gutter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_column_gives_up_a_gutter_unless_it_is_too_narrow() {
        let wide = Rect::new(4, 1, 60, 20);
        assert_eq!(chat_column(wide), (Rect::new(10, 1, 54, 20), 6));
        let narrow = Rect::new(4, 1, 35, 20);
        assert_eq!(chat_column(narrow), (narrow, 0));
        let least = Rect::new(4, 1, 36, 20);
        assert_eq!(chat_column(least).1, 6);
    }
}
