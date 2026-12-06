//! The popup card: one frame for every card that opens over the screen
//! while the pointer is on something (a channel's agents at work, a
//! channel member, what fills the context), so they all look the same.
//! Its border is the [`PopupEdge`] characters in `card_border` round
//! `card_fill`, a blank column inside each side, cleared over what is
//! under it.
//!
//! A card with more lines than rows shows them from a first line
//! ([`render_popup_scrolled`]) and a `┃` thumb in `muted` in the blank
//! column inside its right border, where the thumb's share of the column
//! is the share of the lines shown. The border stays the popup's own.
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
use crate::zui_look::{cell_lines, lines};
use aura_ui::popup::PopupEdge;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    symbols::border,
    text::Line,
    widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget},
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
    render_popup_scrolled(frame, area, lines, 0, hosted, theme);
}

/// Draw `lines` from line `first` in a popup card over `area`, as
/// [`render_popup`] does, with a thumb inside the right border when they
/// are more than its rows.
pub fn render_popup_scrolled(
    frame: &mut Frame,
    area: Rect,
    lines: Vec<Line<'static>>,
    first: usize,
    hosted: bool,
    theme: &Theme,
) {
    let total = lines.len();
    let offset = u16::try_from(first).unwrap_or(u16::MAX);
    let buf = frame.buffer_mut();
    draw_card(buf, area, hosted, theme);
    let inside = Rect {
        x: area.x.saturating_add(2),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(4),
        height: area.height.saturating_sub(2),
    };
    cell_lines::paragraph(buf, inside, lines, (offset, false));
    thumb(frame, area, (total, first), theme);
}

/// A popup card's box over `area`: its fill covering what was under it
/// and its edges, the hosted characters when `hosted`, in the card's
/// border colour.
pub(crate) fn draw_card(buf: &mut Buffer, area: Rect, hosted: bool, theme: &Theme) {
    lines::draw_styled(buf, area, &[], Style::default().bg(card_fill(theme)));
    if area.width < 2 || area.height < 2 {
        return;
    }
    let edge = Style::default().fg(card_border(theme));
    let set = popup_border(hosted);
    let across = usize::from(area.width - 2);
    let rule =
        |left: &str, line: &str, right: &str| format!("{left}{}{right}", line.repeat(across));
    let top = rule(set.top_left, set.horizontal_top, set.top_right);
    let bottom = rule(set.bottom_left, set.horizontal_bottom, set.bottom_right);
    cell_lines::write(buf, (area.x, area.y), &top, area.width, edge);
    for y in area.y + 1..area.bottom() - 1 {
        cell_lines::write(buf, (area.x, y), set.vertical_left, 1, edge);
        cell_lines::write(buf, (area.right() - 1, y), set.vertical_right, 1, edge);
    }
    cell_lines::write(buf, (area.x, area.bottom() - 1), &bottom, area.width, edge);
}

/// The thumb of `total` lines shown from `first` in the blank column
/// inside `area`'s right border; none when every line fits.
fn thumb(frame: &mut Frame, area: Rect, (total, first): (usize, usize), theme: &Theme) {
    let rows = usize::from(area.height).saturating_sub(POPUP_FRAME_ROWS);
    if total <= rows || rows == 0 || area.width < 3 {
        return;
    }
    let column = Rect::new(area.right() - 2, area.y + 1, 1, area.height - 2);
    let mut state = ScrollbarState::new(total - rows + 1)
        .position(first.min(total - rows))
        .viewport_content_length(rows);
    Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(None)
        .thumb_symbol("┃")
        .thumb_style(Style::default().fg(theme.colors.muted))
        .render(column, frame.buffer_mut(), &mut state);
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

    /// `lines` numbered lines in a popup 10 by 6, from line `first`.
    fn scrolled(lines: usize, first: usize) -> Buffer {
        let theme = Theme::default();
        let mut terminal = Terminal::new(TestBackend::new(10, 6)).unwrap();
        terminal
            .draw(|frame| {
                let lines = (0..lines).map(|n| Line::from(format!("l{n}"))).collect();
                let area = Rect::new(0, 0, 10, 6);
                render_popup_scrolled(frame, area, lines, first, false, &theme);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    /// The rows of the blank column inside the right border that hold the
    /// thumb.
    fn thumb_rows(buffer: &Buffer) -> Vec<u16> {
        (1..5).filter(|&y| buffer[(8, y)].symbol() == "┃").collect()
    }

    #[test]
    fn a_scrolled_popup_shows_its_lines_from_the_first_with_a_thumb_inside_the_border() {
        let top = scrolled(8, 0);
        assert_eq!(row(&top, 1), "│ l0    ┃│");
        assert_eq!(row(&top, 4), "│ l3     │");
        assert_eq!(thumb_rows(&top), vec![1, 2]);

        let end = scrolled(8, 4);
        assert_eq!(row(&end, 1), "│ l4     │");
        assert_eq!(row(&end, 4), "│ l7    ┃│");
        assert_eq!(thumb_rows(&end), vec![3, 4]);
        assert_eq!(row(&end, 0), "╭────────╮", "the border stays the popup's");
    }

    #[test]
    fn a_popup_whose_lines_fit_has_no_thumb() {
        let buffer = scrolled(4, 0);
        assert!(thumb_rows(&buffer).is_empty());
        assert_eq!(row(&buffer, 4), "│ l3     │");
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
