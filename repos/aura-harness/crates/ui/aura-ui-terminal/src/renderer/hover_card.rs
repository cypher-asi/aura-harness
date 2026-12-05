//! The frame every hover card in the terminal shares: a rounded
//! `card_border` round `card_fill`, a blank column inside each border,
//! cleared over what is under it and kept on screen. The card of a
//! channel's agents at work (`channel_active_card`) and the card of a
//! channel member (`member_card`) draw their lines in it.

use crate::design::{card_border, card_fill};
use crate::Theme;
use ratatui::{
    layout::Rect,
    style::Style,
    text::Line,
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
    Frame,
};

/// Fewest columns a card takes, borders included.
pub(super) const MIN_WIDTH: usize = 28;
/// Most columns a card takes, borders included.
pub(super) const MAX_WIDTH: usize = 48;
/// Columns of the borders and the blank inside each.
pub(super) const FRAME_COLUMNS: usize = 4;
/// Rows of the borders.
pub(super) const FRAME_ROWS: usize = 2;

/// The card's area: `size` at `anchor`, moved left and up as far as it
/// needs to stay on `screen`.
pub(super) fn place(screen: Rect, (x, y): (u16, u16), (width, height): (u16, u16)) -> Rect {
    let width = width.min(screen.width);
    let height = height.min(screen.height);
    let right = screen.x + screen.width;
    let bottom = screen.y + screen.height;
    Rect::new(
        x.min(right - width).max(screen.x),
        y.min(bottom - height).max(screen.y),
        width,
        height,
    )
}

/// Rows a card of `lines` takes, borders included.
pub(super) fn height_of(lines: usize) -> u16 {
    u16::try_from(lines + FRAME_ROWS).unwrap_or(u16::MAX)
}

/// Draw `lines` in a card over `area`, clearing what is under it.
pub(super) fn draw(frame: &mut Frame, area: Rect, lines: Vec<Line<'static>>, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(card_border(theme)))
        .style(Style::default().bg(card_fill(theme)))
        .padding(Padding::horizontal(1));
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_moves_left_and_up_to_stay_on_screen() {
        let screen = Rect::new(0, 0, 100, 30);
        assert_eq!(place(screen, (40, 5), (30, 8)), Rect::new(40, 5, 30, 8));
        assert_eq!(place(screen, (90, 28), (30, 8)), Rect::new(70, 22, 30, 8));
        assert_eq!(place(screen, (0, 0), (120, 40)), Rect::new(0, 0, 100, 30));
    }
}
