// Pixel positions are whole and small.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use crate::chrome::Chrome;
use crate::geom::Size;
use crate::grid::{Metrics, Palette};
use crate::paint::{Painter, View};
use crate::scene::{Fill, Quad};
use crate::tab_bar::{self, Bar};
use crate::text::TextSystem;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};
use ratatui::widgets::{Block, Widget};

const COLS: u16 = 20;
const ROWS: u16 = 4;
const RED: (u8, u8, u8) = (200, 0, 0);
const BLUE: (u8, u8, u8) = (0, 0, 200);

const fn term((r, g, b): (u8, u8, u8)) -> TermColor {
    TermColor::Rgb(r, g, b)
}

/// A panel from column 2 to column 13, down the whole grid, its border
/// blue.
fn panel() -> (Buffer, Rect) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let pane = Rect::new(2, 0, 12, ROWS);
    Block::bordered()
        .border_style(Style::default().fg(term(BLUE)))
        .render(pane, &mut buffer);
    (buffer, pane)
}

/// Shade row `y` inside the panel red, border to border.
fn shade(buffer: &mut Buffer, y: u16) {
    buffer.set_string(3, y, " ".repeat(10), Style::default().bg(term(RED)));
}

/// The scene of `buffer` with `panes` and `bands` on a 14 px grid, and
/// where its first row is.
fn paint(buffer: &Buffer, panes: &[Rect], bands: &[ListBand]) -> (Vec<Quad>, i32) {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let (bar, chrome) = (Bar::default(), Chrome::default());
    let metrics = Metrics::new(14.0);
    let view = View {
        size: Size::new(168.0, 29.0 + 9.0 + 72.0 + 9.0),
        cells: &buffer.content,
        cols: COLS,
        rows: ROWS,
        prose: &[],
        content: &[],
        panes,
        bands,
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
    let quads = Painter::default()
        .paint_with(&view, &mut text)
        .quads
        .clone();
    let bar = tab_bar::height(&metrics);
    let area = Size::new(view.size.width, view.size.height - bar);
    let top = (bar + metrics.origin(area, COLS).y) as i32;
    (quads, top)
}

/// The solid quads of `color` with their tops at `y`, as `(x0, x1)`,
/// left to right.
fn spans(quads: &[Quad], (r, g, b): (u8, u8, u8), y: i32) -> Vec<(i32, i32)> {
    let mut spans: Vec<_> = quads
        .iter()
        .filter(|q| q.fill == Fill::Solid && q.color[..3] == [r, g, b] && q.y == y)
        .map(|q| (q.x, q.x + q.w as i32))
        .collect();
    spans.sort_unstable();
    spans
}

/// `spans` as one, when each starts where the one before it ends.
fn joined(spans: &[(i32, i32)]) -> Option<(i32, i32)> {
    let (first, rest) = spans.split_first()?;
    rest.iter()
        .try_fold(*first, |(x0, x1), &(a, b)| (a == x1).then_some((x0, b)))
}

#[test]
fn a_rows_fill_runs_on_to_its_panels_border_lines() {
    let (mut buffer, pane) = panel();
    shade(&mut buffer, 1);
    shade(&mut buffer, 2);
    buffer.set_string(13, 2, "┃", Style::default().fg(term(BLUE)));
    let (quads, top) = paint(&buffer, &[pane], &[]);
    for (y, row) in [
        (top + 18, "a row"),
        (top + 36, "a row by the scrollbar's thumb"),
    ] {
        let lines = spans(&quads, BLUE, y);
        assert_eq!(lines.len(), 2, "{row}: {lines:?}");
        let fill = joined(&spans(&quads, RED, y));
        assert_eq!(fill, Some((lines[0].1, lines[1].0)), "{row}: {lines:?}");
    }
    let thumb = spans(&quads, BLUE, top + 36)[1];
    assert_eq!(thumb.1 - thumb.0, 2, "the thumb is a heavy line");

    let (plain, _) = paint(&buffer, &[], &[]);
    let lines = spans(&quads, BLUE, top + 18);
    let cells = joined(&spans(&plain, RED, top + 18)).expect("one fill");
    assert!(
        lines[0].1 < cells.0 && cells.1 < lines[1].0,
        "not in a panel, it keeps to its cells: {cells:?} {lines:?}"
    );
}

#[test]
fn a_fill_keeps_to_its_cells_away_from_a_border_or_where_one_branches_in() {
    let (mut buffer, pane) = panel();
    buffer.set_string(5, 1, "   ", Style::default().bg(term(RED)));
    shade(&mut buffer, 2);
    buffer.set_string(2, 2, "├", Style::default().fg(term(BLUE)));
    let (quads, top) = paint(&buffer, &[pane], &[]);
    let (plain, _) = paint(&buffer, &[], &[]);
    let (row, plain_row) = (spans(&quads, RED, top + 18), spans(&plain, RED, top + 18));
    assert_eq!(row, plain_row, "away from the borders");

    let fill = joined(&spans(&quads, RED, top + 36)).expect("one fill");
    let cells = joined(&spans(&plain, RED, top + 36)).expect("one fill");
    let lines = spans(&quads, BLUE, top + 36);
    assert_eq!(fill.0, cells.0, "the tee's arm comes in on the left");
    assert_eq!(fill.1, lines[1].0, "the line on the right");
}

#[test]
fn a_list_rows_fill_runs_on_to_the_border_lines_at_the_lists_pitch() {
    let (mut buffer, pane) = panel();
    shade(&mut buffer, 1);
    let pitch = Metrics::new(14.0).list_pitch();
    let mut band = ListBand::new(
        pane.x..pane.right(),
        0..ROWS,
        (pitch.fit(ROWS, 1), pitch.tall(1)),
    );
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[pane], &[band]);
    let y = top + 36;
    let lines = spans(&quads, BLUE, y);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(
        joined(&spans(&quads, RED, y)),
        Some((lines[0].1, lines[1].0))
    );
    let red: Vec<_> = quads
        .iter()
        .filter(|q| q.fill == Fill::Solid && q.color[..3] == [200, 0, 0])
        .collect();
    assert!(
        red.len() > 1 && red.iter().all(|q| q.h == 36),
        "a list row filling its half of the band"
    );
}

#[test]
fn a_docked_bands_fill_runs_on_to_its_border_lines_without_a_pane() {
    // A drawer under the chat is no pane: only its band says where its
    // borders are.
    let (mut buffer, pane) = panel();
    shade(&mut buffer, 1);
    let pitch = Metrics::new(14.0).list_pitch();
    let mut band = ListBand::new(
        pane.x..pane.right(),
        0..ROWS,
        (pitch.fit(ROWS, 1), pitch.tall(1)),
    );
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[], &[band]);
    let y = top + 36;
    let lines = spans(&quads, BLUE, y);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(
        joined(&spans(&quads, RED, y)),
        Some((lines[0].1, lines[1].0)),
        "edge to edge: {lines:?}"
    );
}
