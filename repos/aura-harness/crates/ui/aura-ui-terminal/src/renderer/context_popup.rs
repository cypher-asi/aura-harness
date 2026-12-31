//! The card of what fills the context, above the ring at the right end
//! of the footer while the pointer is on the ring or the card, in the
//! hover card frame (`hover_card`) the member and channel cards use: a
//! heading, `CONTEXT` and the panel's meta, then every line of the
//! CONTEXT panel's body, from the panel's own functions
//! (`modals::context_lines`), so the two show the same, then a muted
//! `Click to open`. A click on the ring or the card opens the panel. A
//! front end that draws the ring itself still gets this card in the grid,
//! as a popup, and paints it as it paints the other hover cards.
//!
//! ```text
//!           ╭───────────────────────────────────────────────╮
//!           │ CONTEXT  ◔ 25% of 200k                        │
//!           │                                               │
//!           │ USED  50.0k of 200k tokens, as the model cou… ┃
//!           │   ███▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░░░░░░░░░░░░░  ┃
//!           │                                               │
//!           │ PARTS  measured from their text; messages are │
//!           │   █ System prompt      3.0k   1.5%            │
//!           ╰───────────────────────────────────────────────╯
//!                                    ● Ready  💻 local  ◔ 25%
//! ```
//!
//! It is as wide as the panel's body where the Chat column has room, and
//! as tall as its lines where the column above the ring has room; past
//! that the lines scroll under the wheel, with the popup's thumb inside
//! its right border. Without room for a line there is no card.

use super::hover_card::{self, FRAME_COLUMNS, FRAME_ROWS, MIN_WIDTH};
use super::modals::{context_body_width, context_lines, context_meta, CONTEXT_TITLE};
use crate::app::HoverTarget;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

/// The card's last line: what a press on it does.
pub(super) const HINT: &str = "Click to open";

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
    let want = context_body_width(frame.area(), theme).saturating_add(FRAME_COLUMNS);
    let (x, width) = card_columns(chat, ring, u16::try_from(want).unwrap_or(u16::MAX))?;
    let lines = card_lines(app, usize::from(width) - FRAME_COLUMNS, theme);
    let area = card_rows(chat, ring, lines.len()).map(|(y, height)| Rect {
        x,
        y,
        width,
        height,
    })?;
    let rows = usize::from(area.height) - FRAME_ROWS;
    let max_scroll = lines.len().saturating_sub(rows);
    let scroll = app.context_card_scroll().min(max_scroll);
    hover_card::draw_scrolled(frame, area, lines, scroll, app, theme);
    Some((area, max_scroll))
}

/// Every line of the card, `width` columns of body: the heading, the
/// panel's lines and the hint, a blank line between each.
fn card_lines(app: &App, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let usage = app.context_usage();
    let mut lines = vec![heading(context_meta(app, usage.as_ref()), theme)];
    lines.push(Line::default());
    lines.extend(context_lines(app, usage.as_ref(), width, theme));
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        HINT,
        Style::default().fg(theme.colors.muted),
    )));
    lines
}

/// `CONTEXT  ◔ 25% of 200k`: the panel's title in `text`, then its meta
/// in `muted`, as a member card puts the muted code by the name.
fn heading(meta: Option<String>, theme: &Theme) -> Line<'static> {
    let title = Span::styled(CONTEXT_TITLE, Style::default().fg(theme.colors.text));
    match meta {
        Some(meta) => Line::from(vec![
            title,
            Span::styled(format!("  {meta}"), Style::default().fg(theme.colors.muted)),
        ]),
        None => Line::from(title),
    }
}

/// The card's left column and width: `want` columns, its right edge on
/// the ring's, kept within `chat`'s columns. `None` under the hover
/// cards' [`MIN_WIDTH`].
pub(super) fn card_columns(chat: Rect, ring: Rect, want: u16) -> Option<(u16, u16)> {
    let right = ring.right().min(chat.right());
    let mut width = want.min(chat.width);
    let mut x = right.saturating_sub(width);
    if x < chat.x {
        x = chat.x;
        width = width.min(chat.right().saturating_sub(x));
    }
    (usize::from(width) >= MIN_WIDTH).then_some((x, width))
}

/// The card's top row and height for `lines` of body: its bottom border
/// on the row above `ring`, no higher than `chat`'s top. `None` without
/// room for one line.
pub(super) fn card_rows(chat: Rect, ring: Rect, lines: usize) -> Option<(u16, u16)> {
    let floor = ring.y;
    let frame_rows = u16::try_from(FRAME_ROWS).unwrap_or(u16::MAX);
    let height = u16::try_from(lines)
        .unwrap_or(u16::MAX)
        .saturating_add(frame_rows)
        .min(floor.saturating_sub(chat.y));
    (height > frame_rows && lines > 0).then(|| (floor - height, height))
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
        assert_eq!(card_columns(Rect { width: 27, ..chat }, ring, 62), None);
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

    #[test]
    fn the_heading_is_the_title_then_the_muted_meta() {
        let theme = Theme::default();
        let line = heading(Some("◔ 25% of 200k".into()), &theme);
        assert_eq!(line.to_string(), "CONTEXT  ◔ 25% of 200k");
        assert_eq!(line.spans[0].style.fg, Some(theme.colors.text));
        assert_eq!(line.spans[1].style.fg, Some(theme.colors.muted));
        assert_eq!(heading(None, &theme).to_string(), "CONTEXT");
    }
}
