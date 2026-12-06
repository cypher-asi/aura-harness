//! A dialog's scrollbar: on the right border beside a scrolled list's
//! rows, as a panel draws one, while the list is longer than it shows.
//! Still the terminal's own scrollbar widget; batch 11 of the zui
//! migration gives it the chrome's thumb.

use super::ListScroll;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget},
};

/// Draw the scrollbar of `list` on the right border of `frame`, beside
/// its rows in `body`: the track in `track`'s colour, the thumb in
/// `thumb`'s.
pub(super) fn draw(
    buf: &mut Buffer,
    (frame, body): (Rect, Rect),
    list: ListScroll,
    (track, thumb): (Color, Color),
) {
    let top = body
        .y
        .saturating_add(u16::try_from(list.top).unwrap_or(u16::MAX));
    let bottom = top
        .saturating_add(u16::try_from(list.visible).unwrap_or(u16::MAX))
        .min(body.bottom());
    if list.total <= list.visible || frame.width == 0 || bottom <= top {
        return;
    }
    let column = Rect::new(frame.right() - 1, top, 1, bottom - top);
    let mut state = ScrollbarState::new(list.total - list.visible + 1)
        .position(list.first)
        .viewport_content_length(list.visible);
    Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(Some("│"))
        .track_style(Style::default().fg(track))
        .thumb_symbol("┃")
        .thumb_style(Style::default().fg(thumb))
        .render(column, buf, &mut state);
}
