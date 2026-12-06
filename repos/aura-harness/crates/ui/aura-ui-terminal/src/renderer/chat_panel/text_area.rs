//! Where the chat's and the terminal's text sits in the panel's body.
//!
//! Every front end takes its insets from here: the terminal draws the
//! chat in these columns, and the desktop paints its chat in the text
//! column the grid hands over (`HostedChat::text`). So a front end has
//! no chat insets of its own to keep in step.
//!
//! Decisions:
//!
//! - A channel's chat (the open channel's coordinator on screen,
//!   [`TextInset::Channel`]) reads like a messaging app, not a
//!   conversation with one agent: its column runs the body's full width,
//!   with no width cap and no centering, inset by [`CHANNEL_INSET`] on
//!   each side, three times the design system's [`ROW_INSET`] the to-do
//!   drawer's rows under it keep, so the messages have room to breathe.
//!   A body under [`NARROW_BODY`] columns keeps the [`ROW_INSET`] alone,
//!   so the text keeps its columns and its avatar gutter. The avatar
//!   gutter still comes off the column's left ([`chat_column`]). The
//!   drawer keeps its row inset, as every list does, so a channel's
//!   avatars start two columns right of its icon column.
//! - An agent's own chat, a channel member's chat included
//!   ([`TextInset::Agent`]), keeps its reading column: inset, capped at
//!   [`MAX_CHAT_WIDTH`], narrowed and centered.
//! - A view opened over the chat (a plan, a record, a programmed
//!   agent's panel, [`chat_text_column`]) keeps the agent's column in a
//!   channel too, so those views read the same everywhere.

use crate::components::ROW_INSET;
use crate::renderer::chrome::{body_block, pad_sides};
use crate::Theme;
use ratatui::layout::Rect;

/// Whose text the chat panel's body shows, which sets its insets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::renderer) enum TextInset {
    /// The terminal's commands and output: the panel's side padding
    Terminal,
    /// An agent's chat: the padded, capped and centered reading column
    Agent,
    /// A channel's chat: [`CHANNEL_INSET`] a side, full width
    Channel,
}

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
    let column = terminal_text_area(inner, TextInset::Agent);
    Rect {
        x: column.x,
        width: column.width,
        ..rows
    }
}

/// The text area of the chat and the terminal in `area`, the body's rows.
/// The terminal keeps to the panel's side padding, so output starts at
/// the top left like a terminal's. A channel's chat keeps
/// [`CHANNEL_INSET`] on each side. An agent's chat is inset by two
/// columns, or one on a narrow panel, stops at [`MAX_CHAT_WIDTH`]
/// columns so long lines stay readable, then gives up
/// [`CHAT_NARROW_PERCENT`] of that width and sits centered, with equal
/// padding on both sides.
pub(in crate::renderer) fn terminal_text_area(area: Rect, inset: TextInset) -> Rect {
    match inset {
        TextInset::Terminal => pad_sides(area),
        TextInset::Agent => agent_text_area(area),
        TextInset::Channel => channel_text_area(area),
    }
}

/// Columns of blank space on each side of a channel's chat: three times
/// the to-do drawer's [`ROW_INSET`].
const CHANNEL_INSET: usize = 3 * ROW_INSET;

/// Narrowest body, in columns, a chat keeps its full side padding in;
/// a narrower one keeps a single column a side, where every column of
/// text counts.
const NARROW_BODY: u16 = 40;

/// `area` less [`CHANNEL_INSET`] on each side, or [`ROW_INSET`] under
/// [`NARROW_BODY`] columns; an area too narrow for it keeps its columns.
fn channel_text_area(area: Rect) -> Rect {
    let columns = if area.width < NARROW_BODY {
        ROW_INSET
    } else {
        CHANNEL_INSET
    };
    let inset = u16::try_from(columns).unwrap_or(1);
    if area.width <= 2 * inset {
        return area;
    }
    Rect {
        x: area.x + inset,
        width: area.width - 2 * inset,
        ..area
    }
}

/// An agent's reading column in `area` (see [`terminal_text_area`]).
fn agent_text_area(area: Rect) -> Rect {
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
    if width < NARROW_BODY {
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

    #[test]
    fn each_text_inset_keeps_its_columns() {
        // A channel's chat keeps three times the to-do drawer's `ROW_INSET`.
        let channel_inset = u16::try_from(3 * ROW_INSET).unwrap();
        let body = Rect::new(31, 2, 140, 30);
        let cases = [
            // The panels' side padding.
            (TextInset::Terminal, Rect::new(33, 2, 136, 30)),
            // The agent's reading column, as it always was: inset by 2,
            // capped at 110, 17% narrower (91) and centered.
            (TextInset::Agent, Rect::new(31 + 24, 2, 91, 30)),
            // Three times the drawer's row inset, full width.
            (
                TextInset::Channel,
                Rect::new(31 + channel_inset, 2, 140 - 2 * channel_inset, 30),
            ),
        ];
        for (inset, want) in cases {
            assert_eq!(terminal_text_area(body, inset), want, "{inset:?}");
        }
    }

    #[test]
    fn a_narrow_agent_chat_keeps_one_column_and_a_channel_too_narrow_keeps_all() {
        let narrow = Rect::new(0, 0, 30, 5);
        // Inset by 1 (28), then 17% narrower (23), centered.
        assert_eq!(
            terminal_text_area(narrow, TextInset::Agent),
            Rect::new(3, 0, 23, 5)
        );
        // A channel under 40 columns keeps one column a side, not three.
        assert_eq!(
            terminal_text_area(narrow, TextInset::Channel),
            Rect::new(1, 0, 28, 5)
        );
        let least = Rect::new(0, 0, 40, 5);
        assert_eq!(
            terminal_text_area(least, TextInset::Channel),
            Rect::new(3, 0, 34, 5)
        );
        let sliver = Rect::new(0, 0, 2, 5);
        assert_eq!(terminal_text_area(sliver, TextInset::Channel), sliver);
    }

    #[test]
    fn views_over_the_chat_keep_the_agents_column() {
        let theme = Theme::cyber();
        let panel = Rect::new(30, 0, 142, 40);
        let rows = Rect::new(0, 5, 1, 10);
        let inner = body_block(false, &theme).inner(panel);
        let agent = terminal_text_area(inner, TextInset::Agent);
        let column = chat_text_column(panel, rows, false, &theme);
        assert_eq!((column.x, column.width), (agent.x, agent.width));
        assert_eq!((column.y, column.height), (rows.y, rows.height));
    }
}
