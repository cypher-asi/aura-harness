//! The card of what fills the context, above the ring at the right end
//! of the footer while the pointer is on the ring or the card: the
//! CONTEXT panel itself, its meta and every line of its body, from the
//! panel's own functions (`modals::context_lines`), so the two show the
//! same. A click on the ring or the card opens the panel. A front end
//! that draws the ring itself still gets this card in the grid, as a
//! popup, and paints it as it paints the menus.
//!
//! ```text
//!           ┌ CONTEXT ─────────────────────── ◔ 25% of 200k ┐
//!           │ USED  50.0k of 200k tokens, as the model cou… ┃
//!           │   ███▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░░░░░░░░░░░░░  ┃
//!           │                                               │
//!           │ PARTS  measured from their text; messages are │
//!           │   █ System prompt      3.0k   1.5%            │
//!           └─────────────────────────────── click to open ┘
//!                                    ● Ready  💻 local  ◔ 25%
//! ```
//!
//! It is as wide as the panel's body where the Chat column has room, and
//! as tall as its lines where the column above the ring has room; past
//! that the lines scroll under the wheel, with a scrollbar on the right
//! border. Without room for a line there is no card.

use super::modals::{context_body_width, context_lines, context_meta, CONTEXT_TITLE};
use crate::app::HoverTarget;
use crate::components::popup_block;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{
        Clear, Padding, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget,
    },
    Frame,
};

/// Fewest columns the card is drawn in.
const MIN_WIDTH: u16 = 24;
/// Columns the borders and the blank column inside each take.
const FRAME_COLUMNS: u16 = 4;
/// Rows the borders take.
const FRAME_ROWS: u16 = 2;
/// The hint in the bottom border.
const HINT: &str = "click to open";

/// Draw the card over the bottom of the Chat column, above the ring and
/// within the columns of `chat`, the column's body, while the pointer is
/// on the ring or the card and no modal hides it. Returns where it was
/// drawn and the most lines it can scroll.
pub(super) fn render(
    frame: &mut Frame,
    chat: Rect,
    app: &App,
    theme: &Theme,
) -> Option<(Rect, usize)> {
    if app.hover() != Some(HoverTarget::ContextRing) || app.modal().is_some() {
        return None;
    }
    let ring = app.context_ring_area()?;
    let want = u16::try_from(context_body_width(frame.area(), theme))
        .unwrap_or(u16::MAX)
        .saturating_add(FRAME_COLUMNS);
    let (x, width) = card_columns(chat, ring, want)?;
    let usage = app.context_usage();
    let body = usize::from(width - FRAME_COLUMNS);
    let lines = context_lines(app, usage.as_ref(), body, theme);
    let area = card_rows(chat, ring, lines.len()).map(|(y, height)| Rect {
        x,
        y,
        width,
        height,
    })?;
    let rows = usize::from(area.height - FRAME_ROWS);
    let total = lines.len();
    let max_scroll = total.saturating_sub(rows);
    let scroll = app.context_card_scroll().min(max_scroll);
    let mut block =
        popup_block(Some(CONTEXT_TITLE), Some(HINT), theme).padding(Padding::horizontal(1));
    if let Some(meta) = context_meta(app, usage.as_ref()) {
        let meta = Span::styled(format!(" {meta} "), Style::default().fg(theme.colors.muted));
        block = block.title_top(Line::from(meta).right_aligned());
    }
    let offset = u16::try_from(scroll).unwrap_or(u16::MAX);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block).scroll((offset, 0)), area);
    if max_scroll > 0 {
        scrollbar(frame, area, (total, rows, scroll), theme);
    }
    Some((area, max_scroll))
}

/// The card's left column and width: `want` columns, its right edge on
/// the ring's, kept within `chat`'s columns. `None` under [`MIN_WIDTH`].
fn card_columns(chat: Rect, ring: Rect, want: u16) -> Option<(u16, u16)> {
    let right = ring.right().min(chat.right());
    let mut width = want.min(chat.width);
    let mut x = right.saturating_sub(width);
    if x < chat.x {
        x = chat.x;
        width = width.min(chat.right().saturating_sub(x));
    }
    (width >= MIN_WIDTH).then_some((x, width))
}

/// The card's top row and height for `lines` of body: its bottom border
/// on the row above `ring`, no higher than `chat`'s top. `None` without
/// room for one line.
fn card_rows(chat: Rect, ring: Rect, lines: usize) -> Option<(u16, u16)> {
    let floor = ring.y;
    let height = u16::try_from(lines)
        .unwrap_or(u16::MAX)
        .saturating_add(FRAME_ROWS)
        .min(floor.saturating_sub(chat.y));
    (height > FRAME_ROWS && lines > 0).then(|| (floor - height, height))
}

/// The scrollbar on the right border beside the card's lines, as a
/// dialog draws one: `total` lines, `rows` of them shown from `first`.
fn scrollbar(
    frame: &mut Frame,
    area: Rect,
    (total, rows, first): (usize, usize, usize),
    theme: &Theme,
) {
    let track = Rect::new(area.right() - 1, area.y + 1, 1, area.height - FRAME_ROWS);
    let mut state = ScrollbarState::new(total - rows + 1)
        .position(first)
        .viewport_content_length(rows);
    Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(Some("│"))
        .track_style(Style::default().fg(theme.colors.muted))
        .thumb_symbol("┃")
        .thumb_style(Style::default().fg(theme.colors.foreground))
        .render(track, frame.buffer_mut(), &mut state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_right_aligned_with_the_ring_within_the_chat_columns() {
        let chat = Rect::new(10, 2, 100, 20);
        let ring = Rect::new(100, 23, 5, 1);
        assert_eq!(card_columns(chat, ring, 62), Some((43, 62)));
        assert_eq!(
            card_columns(Rect { width: 30, ..chat }, ring, 62),
            Some((10, 30)),
            "a narrow chat narrows it"
        );
        assert_eq!(card_columns(Rect { width: 20, ..chat }, ring, 62), None);
    }

    #[test]
    fn the_card_stands_on_the_ring_and_is_cut_to_the_room_above_it() {
        let chat = Rect::new(10, 2, 100, 20);
        let ring = Rect::new(100, 23, 5, 1);
        assert_eq!(card_rows(chat, ring, 7), Some((14, 9)), "every line");
        assert_eq!(
            card_rows(Rect { y: 16, ..chat }, ring, 7),
            Some((16, 7)),
            "five lines on a short chat, the rest scrolled to"
        );
        assert_eq!(card_rows(Rect { y: 20, ..chat }, ring, 7), Some((20, 3)));
        assert_eq!(card_rows(Rect { y: 21, ..chat }, ring, 7), None);
        assert_eq!(card_rows(chat, ring, 0), None);
    }
}
