// Pixel positions become cells and back.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use super::*;
use crate::chrome::Chrome;
use crate::grid::Palette;
use crate::paint::{PanelList, View};
use crate::scene::{Fill, Quad};
use crate::tab_bar::{self, Bar};
use crate::text::TextSystem;
use aura_ui_terminal::{ContentRun, TextSlide};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};

const COLS: u16 = 20;
const ROWS: u16 = 4;
const RED: TermColor = TermColor::Rgb(200, 0, 0);
const BLUE: TermColor = TermColor::Rgb(0, 0, 200);

/// A 14 px grid: rows 18 px, a single-line list's rows 27.
fn metrics() -> Metrics {
    Metrics::new(14.0)
}

/// A single-line list over the whole grid, as the pitch fits it: 2 of
/// its 4 rows, 27 px each.
fn band() -> ListBand {
    let pitch = metrics().list_pitch();
    ListBand::new(0..COLS, 0..ROWS, (pitch.fit(ROWS, 1), pitch.tall(1)))
}

#[test]
fn every_item_gets_half_a_row_more() {
    let metrics = metrics();
    assert!((metrics.cell.height - 18.0).abs() < f32::EPSILON);
    let pitch = metrics.list_pitch();
    assert_eq!((pitch.cell, pitch.gap), (18, 9));
    assert_eq!(pitch.tall(1), 27, "a single-line row: 1.5 rows");
    assert_eq!(
        pitch.tall(2),
        23,
        "a two-line item's lines: 2.5 rows an item"
    );
    assert_eq!(pitch.fit(ROWS, 1), 2);
    assert_eq!(pitch.fit(ROWS, 2), 2, "one whole two-line item");
}

#[test]
fn the_pointer_finds_the_row_drawn_under_it() {
    let bands = [band()];
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(&bands, metrics(), plain, y).y
    };
    assert_eq!(at(5.0), 0);
    assert_eq!(at(26.0), 0, "the bottom of the first row");
    assert_eq!(at(27.0 + 5.0), 1, "the second stretched row");
    assert_eq!(at(2.0 * 27.0 + 1.0), 2, "under the stretched rows");
    let outside = Position::new(3, 1);
    assert_eq!(cell_in_bands(&[], metrics(), outside, 30.0), outside);

    // A two-line list: an item's lines 23 px each, the item 46.
    let items = [ListBand::new(0..COLS, 0..ROWS, (2, 23))];
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(&items, metrics(), plain, y).y
    };
    assert_eq!(at(10.0), 0, "the item's name");
    assert_eq!(at(23.0 + 10.0), 1, "its detail");
    assert_eq!(at(46.0 + 1.0), 2, "under the item");
}

#[test]
fn the_pointer_on_a_menu_over_a_band_is_on_the_menu() {
    let mut band = band();
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    band.capture(&buffer);
    buffer.set_string(5, 1, "menu", Style::default());
    band.cover(&buffer);
    let on_menu = Position::new(6, 1);
    assert_eq!(cell_in_bands(&[band], metrics(), on_menu, 20.0), on_menu);
}

/// The scene of `buffer` with `bands`, and where its grid's first row is.
fn paint(buffer: &Buffer, bands: &[ListBand]) -> (Vec<Quad>, i32) {
    paint_sliding(buffer, bands, &[])
}

/// [`paint`], with `slides` moving through their rows.
fn paint_sliding(buffer: &Buffer, bands: &[ListBand], slides: &[TextSlide]) -> (Vec<Quad>, i32) {
    paint_view(buffer, bands, slides, (&[], &[], &[]))
}

/// What a grid has besides its cells: the runs of the content face, the
/// panels and the lists drawn from their views.
type Beside<'a> = (&'a [ContentRun], &'a [Rect], &'a [PanelList]);

/// [`paint_sliding`], with what the grid has `beside` its cells.
fn paint_view(
    buffer: &Buffer,
    bands: &[ListBand],
    slides: &[TextSlide],
    (content, panes, lists): Beside<'_>,
) -> (Vec<Quad>, i32) {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let (bar, chrome) = (Bar::default(), Chrome::default());
    let metrics = metrics();
    let view = View {
        size: Size::new(168.0, 29.0 + 9.0 + 72.0 + 9.0),
        cells: &buffer.content,
        cols: COLS,
        rows: ROWS,
        prose: &[],
        content,
        panes,
        bands,
        lists,
        cursor: None,
        metrics,
        palette,
        bar: &bar,
        chrome: &chrome,
        slide: None,
        slides,
        canvas: None,
        workflow: None,
        context: None,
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

/// The solid quads of `color`, as `(y, h)`.
fn fills(quads: &[Quad], (r, g, b): (u8, u8, u8)) -> Vec<(i32, u32)> {
    quads
        .iter()
        .filter(|q| q.fill == Fill::Solid && q.color[..3] == [r, g, b])
        .map(|q| (q.y, q.h))
        .collect()
}

#[test]
fn a_bands_rows_are_painted_a_list_row_tall() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    buffer.set_string(0, 1, "  row one  ", Style::default().bg(RED));
    let (plain, top) = paint(&buffer, &[]);
    assert_eq!(fills(&plain, (200, 0, 0)), [(top + 18, 18)]);

    let mut band = band();
    band.capture(&buffer);
    band.cover(&buffer);
    let (tall, top) = paint(&buffer, &[band]);
    assert_eq!(
        fills(&tall, (200, 0, 0)),
        [(top + 27, 27)],
        "row 1 at 1 \u{d7} 27"
    );
}

#[test]
fn what_is_drawn_over_a_band_stays_where_the_grid_has_it() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    buffer.set_string(0, 1, "  row one  ", Style::default().bg(RED));
    let mut band = band();
    band.capture(&buffer);
    // A menu over the list's second row, drawn after the panels.
    buffer.set_string(4, 1, "menu", Style::default().bg(BLUE));
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band]);
    assert_eq!(
        fills(&quads, (0, 0, 200)),
        [(top + 18, 18)],
        "the menu, unstretched"
    );
    assert!(
        fills(&quads, (200, 0, 0))
            .iter()
            .all(|&(y, h)| (y, h) == (top + 27, 27)),
        "the row under it, stretched from the copy"
    );
}

#[test]
fn a_status_line_slides_inside_its_tall_row() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    buffer.set_string(2, 1, "Working…", Style::default());
    // A two-line list: an item's lines 23 px each.
    let mut band = ListBand::new(0..COLS, 0..ROWS, (2, 23));
    band.capture(&buffer);
    band.cover(&buffer);
    let bands = [band];
    let glyphs = |quads: Vec<Quad>| -> Vec<Quad> {
        quads.into_iter().filter(|q| q.fill == Fill::Mask).collect()
    };
    let (resting, top) = paint(&buffer, &bands);
    let resting = glyphs(resting);
    assert!(!resting.is_empty());

    let slide = TextSlide {
        y: 1,
        x: 2,
        width: 12,
        from: "Working…".to_string(),
        to: "Read parser.rs".to_string(),
        t: 0.5,
    };
    let (sliding, _) = paint_sliding(&buffer, &bands, std::slice::from_ref(&slide));
    let sliding = glyphs(sliding);
    assert!(
        sliding
            .iter()
            .all(|g| g.y >= top + 23 && g.bottom() <= top + 46),
        "clipped to the item's second line: {sliding:?}"
    );
    assert!(
        sliding.iter().any(|g| g.bottom() < resting[0].bottom()),
        "the old line leaves upward: {sliding:?}"
    );
    assert!(
        sliding.iter().any(|g| g.y > resting[0].y),
        "the new line comes in from below: {sliding:?}"
    );
}

mod centring;
mod views;
