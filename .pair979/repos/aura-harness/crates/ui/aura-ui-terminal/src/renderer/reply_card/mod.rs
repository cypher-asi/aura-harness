//! The reply card: while the user writes a reply to a message of the
//! chat (`app/reply`), a card right above the input says to what. With
//! the to-do drawer open above the input, the card sits above the drawer
//! instead (`column_rows.rs`).
//!
//! ```text
//! ├──────────────────────────────────────────────────┤
//! │ ╭──────────────────────────────────────────────╮ │
//! │ │ ↩ Replying to RUS561                      ✕  │ │
//! │ │ The merge queue is green; shipping the fix…  │ │
//! │ ╰──────────────────────────────────────────────╯ │
//! ├──────────────────────────────────────────────────┤
//! │ →  What the user types                           │
//! ```
//!
//! It is a part stacked under the chat body, in the same column of
//! borders as the drawer and the input: the line above it is the part
//! above's, its own bottom border the line above the next. Inside, a
//! blank column from each side, is a card like the hover cards: the
//! popup's edges in `card_border` round `card_fill` (the hosted edges
//! where the front end draws them, as `hover_card` does). Its first line
//! is `↩ Replying to` in `muted` and the author in bold `text`, then
//! the standard small close button (`Icon::Close`, lit under the
//! pointer), which cancels the reply; its second the quote's first words
//! in `muted`, cut with `…`. It is a zui tree (`view.rs`, `style.rs`)
//! painted into its cells by the cell painter.

mod style;
mod view;

#[cfg(test)]
mod tests;

use super::chrome::stacked_block;
use super::input::join_divider;
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::zui_look::frame as zui_frame;
use crate::zui_look::{cells, TermColors};
use crate::{App, Icon, Theme};
use ratatui::{layout::Rect, Frame};
use zui::layout::MonoMeasure;
use zui::Node;

/// Rows of the card itself: its edges and its two lines.
const CARD_ROWS: u16 = 4;

/// Rows the part takes: the card and the part's bottom border.
pub(super) const ROWS: u16 = CARD_ROWS + 1;

/// Narrowest column the card is drawn in.
const MIN_WIDTH: u16 = 24;

/// Rows the card takes in a column `width` wide: [`ROWS`] while a reply
/// is shown, else none.
pub(super) fn height(app: &App, width: u16) -> u16 {
    if app.shown_reply().is_some() && width >= MIN_WIDTH {
        ROWS
    } else {
        0
    }
}

/// The card's close button, lit while `lit`.
fn close_button(lit: bool) -> Button {
    Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small).with_hover(lit)
}

/// Draw the card in `area`, its rows in the Chat column, and note where
/// its close button went.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let Some(reply) = app.shown_reply().cloned() else {
        app.set_reply_close(None);
        return;
    };
    if area.height < ROWS || area.width < MIN_WIDTH {
        app.set_reply_close(None);
        return;
    }
    let buf = frame.buffer_mut();
    let block = stacked_block(theme);
    let inner = block.inner(area);
    zui_frame::clear(buf, area);
    block.draw(buf, area, theme);
    join_divider(frame, area, theme);
    let card = Rect {
        x: inner.x + 1,
        width: inner.width - 2,
        height: CARD_ROWS,
        ..inner
    };
    let close = close_button(app.reply_close_lit());
    let look = view::Look {
        theme,
        close: &close,
        hosted: app.front_end_draws_icons(),
        icons: app.host_icons(),
    };
    let shown = view::card_lines(&reply, card.width, &look);
    paint(frame, card, &shown, theme);
    app.set_reply_close(Some(close_cell(card, &close)));
}

/// The cells of `close` on the card's first line, against its right edge.
fn close_cell(card: Rect, close: &Button) -> Rect {
    let width = u16::try_from(close.width()).unwrap_or(u16::MAX);
    Rect::new(card.right().saturating_sub(1 + width), card.y + 1, width, 1)
}

/// Lay the card of `shown` out over `card` and paint it into its cells.
fn paint(frame: &mut Frame, card: Rect, shown: &[ratatui::text::Line<'_>], theme: &Theme) {
    let mut colors = TermColors::of(theme);
    let tokens = style::tokens(theme, &mut colors);
    let look = zui::Theme::new("reply card", tokens, style::rules());
    let root: Node = view::node(shown, card.width, &mut colors);
    let room = zui::Rect::new(0.0, 0.0, f32::from(card.width), f32::from(card.height));
    let laid = zui::render(&root, &look, room, &MonoMeasure::CELLS);
    cells::paint_in(&laid.list, frame.buffer_mut(), card, &colors);
}
