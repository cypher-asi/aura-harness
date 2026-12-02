// Pixel positions are whole and small.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use crate::chrome::Chrome;
use crate::geom::{rgba, Size};
use crate::grid::{Metrics, Palette};
use crate::paint::{Painter, View};
use crate::scene::{Fill, Quad};
use crate::tab_bar::{self, Bar};
use crate::text::TextSystem;
use aura_ui_terminal::NoticeLift;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};
use ratatui::widgets::{Block, Widget};
use std::ops::Range;

const COLS: u16 = 20;
const ROWS: u16 = 8;
const BLUE: [u8; 3] = [0, 0, 200];

/// Half a row above row 5 of a panel from column 2 to 13, whose own
/// bottom row is 7.
const LIFT: NoticeLift = NoticeLift {
    x: 2,
    width: 12,
    row: 5,
    bottom: 7,
    up: 0.5,
};

/// The panel, its border blue, as the terminal UI draws it while a notice
/// opens: its bottom border on row 5, over its rows, and only background
/// under it.
fn raised() -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let line = Style::default().fg(TermColor::Rgb(BLUE[0], BLUE[1], BLUE[2]));
    Block::bordered()
        .border_style(line)
        .render(Rect::new(2, 0, 12, ROWS), &mut buffer);
    for y in 1..5 {
        buffer.set_string(3, y, "item", Style::default());
    }
    buffer.set_string(2, 5, format!("└{}┘", "─".repeat(10)), line);
    for y in 6..ROWS {
        buffer.set_string(2, y, " ".repeat(12), Style::default());
    }
    buffer
}

/// The frame of `buffer`, what `lift` draws over it, where the grid's
/// first row is and how tall a row is.
fn paint(buffer: &Buffer, lift: &NoticeLift) -> (Vec<Quad>, Vec<Quad>, i32, i32) {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let (bar, chrome) = (Bar::default(), Chrome::default());
    let metrics = Metrics::new(14.0);
    let view = View {
        size: Size::new(240.0, 220.0),
        cells: &buffer.content,
        cols: COLS,
        rows: ROWS,
        prose: &[],
        content: &[],
        panes: &[],
        bands: &[],
        lists: &[],
        cursor: None,
        metrics,
        palette,
        bar: &bar,
        chrome: &chrome,
        slide: None,
        slides: &[],
        canvas: None,
        workflow: None,
        context: None,
        fold: None,
        chat: None,
    };
    let mut text = TextSystem::new();
    let mut painter = Painter::default();
    let frame = painter.paint_with(&view, &mut text).quads.clone();
    painter.lift_notice_with(&view, lift, &mut text);
    let over = painter.scene().quads[frame.len()..].to_vec();
    let bar = tab_bar::height(&metrics);
    let area = Size::new(view.size.width, view.size.height - bar);
    let top = (bar + metrics.origin(area, COLS).y) as i32;
    (frame, over, top, metrics.cell.height as i32)
}

/// The blue quads of `quads` that start in the pixel rows `rows`, `by`
/// pixels lower, as `(x, y, w, h)`.
fn lines(quads: &[Quad], rows: Range<i32>, by: i32) -> Vec<(i32, i32, u32, u32)> {
    let mut lines: Vec<_> = quads
        .iter()
        .filter(|q| q.color[..3] == BLUE && rows.contains(&q.y))
        .map(|q| (q.x, q.y + by, q.w, q.h))
        .collect();
    lines.sort_unstable();
    lines
}

#[test]
fn a_border_between_two_rows_is_drawn_the_rest_of_the_way_up_on_the_panels_background() {
    let (frame, over, top, row) = paint(&raised(), &LIFT);
    let on_row = top + 5 * row;
    let up = on_row - row / 2;
    let bg = rgba(Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber")).bg);

    let fill = over.first().expect("the background under the border");
    assert_eq!((fill.fill, fill.color), (Fill::Solid, bg));
    assert_eq!(
        (fill.y, fill.y + fill.h as i32),
        (up, top + 8 * row),
        "from the border down to the panel's own bottom row"
    );
    let border = lines(&over, up..up + row, 0);
    assert!(!border.is_empty(), "{over:?}");
    assert_eq!(
        border,
        lines(&frame, on_row..on_row + row, -row / 2),
        "the grid's border, half a row higher"
    );
    let (x0, x1) = (fill.x, fill.x + fill.w as i32);
    let inside = |&(x, _, w, _): &(i32, i32, u32, u32)| x0 <= x && x + w as i32 <= x1;
    assert!(border.iter().all(inside), "the panel's width");
}

#[test]
fn a_border_on_no_row_of_the_grid_draws_nothing() {
    let off = NoticeLift { row: ROWS, ..LIFT };
    let (_, over, ..) = paint(&raised(), &off);
    assert!(over.is_empty(), "{over:?}");
}
