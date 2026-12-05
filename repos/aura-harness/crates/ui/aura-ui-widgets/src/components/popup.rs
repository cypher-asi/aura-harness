//! The popup card: one frame for every card that opens over the screen
//! while the pointer is on something (a channel's agents at work, a
//! channel member), so they all look the same. Its border is the
//! [`PopupEdge`] characters in `card_border` round `card_fill`, a blank
//! column inside each side, cleared over what is under it.
//!
//! A terminal shows the rounded box characters. A front end that draws
//! shapes itself (`hosted`) gets [`PopupEdge::hosted`] in the same cells
//! and paints one border [`aura_ui::popup::BORDER_WIDTH`] thick on the
//! card's outside, its outer corners rounded to
//! [`aura_ui::popup::CORNER_RADIUS`], the fill running up to it and
//! following the curve, with no line inside.
//!
//! ```text
//! ╭──────────────────────────╮
//! │ RUS431 VM login token    │
//! ╰──────────────────────────╯
//! ```

use crate::design::{card_border, card_fill};
use crate::themes::Theme;
use aura_ui::popup::PopupEdge;
use ratatui::{
    layout::Rect,
    style::Style,
    symbols::border,
    text::Line,
    widgets::{Block, Borders, Clear, Padding, Paragraph},
    Frame,
};

/// Columns a popup's frame takes: the borders and the blank inside each.
pub const POPUP_FRAME_COLUMNS: usize = 4;
/// Rows a popup's frame takes: the borders.
pub const POPUP_FRAME_ROWS: usize = 2;

/// The border characters of a popup, hosted or the terminal's.
#[must_use]
pub const fn popup_border(hosted: bool) -> border::Set<'static> {
    border::Set {
        top_left: PopupEdge::TopLeft.glyph(hosted),
        top_right: PopupEdge::TopRight.glyph(hosted),
        bottom_left: PopupEdge::BottomLeft.glyph(hosted),
        bottom_right: PopupEdge::BottomRight.glyph(hosted),
        vertical_left: PopupEdge::Left.glyph(hosted),
        vertical_right: PopupEdge::Right.glyph(hosted),
        horizontal_top: PopupEdge::Top.glyph(hosted),
        horizontal_bottom: PopupEdge::Bottom.glyph(hosted),
    }
}

/// Draw `lines` in a popup card over `area`, clearing what is under it;
/// its edges are the hosted characters when `hosted`.
pub fn render_popup(
    frame: &mut Frame,
    area: Rect,
    lines: Vec<Line<'static>>,
    hosted: bool,
    theme: &Theme,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(popup_border(hosted))
        .border_style(Style::default().fg(card_border(theme)))
        .style(Style::default().bg(card_fill(theme)))
        .padding(Padding::horizontal(1));
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    fn drawn(hosted: bool) -> Buffer {
        let theme = Theme::default();
        let mut terminal = Terminal::new(TestBackend::new(12, 4)).unwrap();
        terminal
            .draw(|frame| {
                let lines = vec![Line::from("one"), Line::from("two")];
                render_popup(frame, Rect::new(0, 0, 10, 4), lines, hosted, &theme);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn row(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().to_owned())
            .collect()
    }

    #[test]
    fn a_terminal_popup_is_a_rounded_border_with_its_lines_inside() {
        let buffer = drawn(false);
        assert_eq!(row(&buffer, 0), "╭────────╮  ");
        assert_eq!(row(&buffer, 1), "│ one    │  ");
        assert_eq!(row(&buffer, 2), "│ two    │  ");
        assert_eq!(row(&buffer, 3), "╰────────╯  ");
    }

    #[test]
    fn a_hosted_popup_writes_the_edges_private_use_characters_in_the_same_cells() {
        let buffer = drawn(true);
        let at = |x: u16, y: u16| buffer[(x, y)].symbol().to_owned();
        assert_eq!(at(0, 0), PopupEdge::TopLeft.hosted());
        assert_eq!(at(5, 0), PopupEdge::Top.hosted());
        assert_eq!(at(9, 0), PopupEdge::TopRight.hosted());
        assert_eq!(at(0, 1), PopupEdge::Left.hosted());
        assert_eq!(at(9, 2), PopupEdge::Right.hosted());
        assert_eq!(at(0, 3), PopupEdge::BottomLeft.hosted());
        assert_eq!(at(5, 3), PopupEdge::Bottom.hosted());
        assert_eq!(at(9, 3), PopupEdge::BottomRight.hosted());
        assert_eq!(at(2, 1), "o", "the lines stay where they were");
    }

    #[test]
    fn the_card_is_filled_and_its_border_takes_the_card_colors() {
        let theme = Theme::default();
        let buffer = drawn(true);
        for (x, y) in [(0, 0), (4, 1), (9, 3)] {
            assert_eq!(buffer[(x, y)].bg, card_fill(&theme), "({x}, {y})");
        }
        assert_eq!(buffer[(0, 0)].fg, card_border(&theme));
        assert_eq!(buffer[(11, 0)].symbol(), " ", "nothing drawn outside");
    }
}
