// Pixel positions become cells and back.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use super::*;
use crate::chrome::Chrome;
use crate::geom::Size;
use crate::grid::Palette;
use crate::paint::{PanelList, View};
use crate::scene::{Fill, Quad};
use crate::tab_bar::{self, Bar};
use crate::text::TextSystem;
use aura_ui_terminal::{CellRun, RunKind, TextSlide};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};
use ratatui::widgets::{Block, Widget};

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
        cell_in_bands(&bands, metrics(), &[], 0, plain, y).y
    };
    // Two drawn rows share the band's 72 px, 36 each.
    assert_eq!(at(5.0), 0);
    assert_eq!(at(35.0), 0, "the bottom of the first row");
    assert_eq!(at(36.0 + 5.0), 1, "the second row");
    assert_eq!(at(71.0), 1, "the rows fill the band");
    let outside = Position::new(3, 1);
    assert_eq!(
        cell_in_bands(&[], metrics(), &[], 0, outside, 30.0),
        outside
    );

    // A two-line list over the same band fills it the same way, 36 px a line.
    let items = [ListBand::new(0..COLS, 0..ROWS, (2, 23))];
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(&items, metrics(), &[], 0, plain, y).y
    };
    assert_eq!(at(10.0), 0, "the item's name");
    assert_eq!(at(36.0 + 10.0), 1, "its detail");
    assert_eq!(at(71.0), 1, "the item fills the band");
}

#[test]
fn the_pointer_on_a_menu_over_a_band_is_on_the_menu() {
    let mut band = band();
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    band.capture(&buffer);
    buffer.set_string(5, 1, "menu", Style::default());
    band.cover(&buffer);
    let on_menu = Position::new(6, 1);
    assert_eq!(
        cell_in_bands(&[band], metrics(), &[], 0, on_menu, 20.0),
        on_menu
    );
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
type Beside<'a> = (&'a [CellRun], &'a [Rect], &'a [PanelList]);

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
    let rows = buffer.area.height;
    let view = View {
        size: Size::new(168.0, 29.0 + 9.0 + f32::from(rows) * 18.0 + 9.0),
        cells: &buffer.content,
        cols: COLS,
        rows,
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
        [(top + 36, 36)],
        "row 1 fills its half of the band"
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
            .all(|&(y, h)| (y, h) == (top + 36, 36)),
        "the row under it, filling its half of the band"
    );
}

#[test]
fn a_notice_over_a_band_hides_the_row_stretched_under_it() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    buffer.set_string(0, 1, "  row one  ", Style::default().bg(RED));
    let mut band = band();
    band.capture(&buffer);
    // Words with no fill of their own over the band's third row, where
    // the second row is stretched to.
    buffer.set_string(1, 2, "lilt illicit", Style::default());
    band.cover(&buffer);
    let words = [CellRun {
        y: 2,
        x: 1,
        width: 12,
        kind: RunKind::Content,
    }];
    let (quads, top) = paint_view(&buffer, &[band.clone()], &[], (&words, &[], &[]));
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let [r, g, b, _] = crate::geom::rgba(palette.bg);
    let solid = |(r, g, b): (u8, u8, u8), y: i32, h: u32| {
        quads.iter().position(|q| {
            q.fill == Fill::Solid && q.color[..3] == [r, g, b] && (q.y, q.h) == (y, h)
        })
    };
    let row = solid((200, 0, 0), top + 36, 36).expect("the stretched row");
    let screen = solid((r, g, b), top + 36, 18).expect("the screen's background");
    assert!(row < screen, "painted over the stretched row");

    let glyphs = |quads: &[Quad]| -> Vec<i32> {
        quads
            .iter()
            .filter(|q| q.fill == Fill::Mask && (top + 36..top + 54).contains(&q.y))
            .map(|q| q.x)
            .collect()
    };
    let (terminal, _) = paint_view(&buffer, &[band], &[], (&[], &[], &[]));
    assert_ne!(glyphs(&quads), glyphs(&terminal), "in the content face");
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
            .all(|g| g.y >= top + 36 && g.bottom() <= top + 72),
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

/// The solid quads of `color`, top to bottom.
fn solids(quads: &[Quad], (r, g, b): (u8, u8, u8)) -> Vec<&Quad> {
    let mut found: Vec<_> = quads
        .iter()
        .filter(|quad| quad.fill == Fill::Solid && quad.color[..3] == [r, g, b])
        .collect();
    found.sort_by_key(|quad| (quad.y, quad.x));
    found
}

#[test]
fn a_two_line_items_lines_are_square_and_meet() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    buffer.set_string(0, 0, "name", Style::default().bg(RED));
    buffer.set_string(0, 1, "task", Style::default().bg(RED));
    let mut band = ListBand::new(0..COLS, 0..2, (2, 23));
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band]);
    let red = solids(&quads, (200, 0, 0));
    assert_eq!(red.len(), 2, "{red:?}");
    assert!(red.iter().all(|quad| quad.radius == 0), "square: {red:?}");
    assert_eq!(red[0].y, top);
    assert_eq!(
        red[0].y + i32::try_from(red[0].h).unwrap_or(i32::MAX),
        red[1].y,
        "the two lines meet"
    );
}

#[test]
fn a_highlighted_row_meets_its_panels_borders_square() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let pane = Rect::new(2, 0, 12, ROWS);
    Block::bordered().render(pane, &mut buffer);
    let shade = Style::default().bg(RED);
    buffer.set_string(3, 1, " ".repeat(10), shade);
    buffer.set_string(3, 2, " ".repeat(10), shade);
    let mut band = ListBand::new(pane.x..pane.right(), 1..3, (2, 23));
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, _) = paint_view(&buffer, &[band], &[], (&[], &[pane], &[]));
    let red = solids(&quads, (200, 0, 0));
    assert!(!red.is_empty(), "the highlight is drawn");
    assert!(
        red.iter().all(|quad| quad.radius == 0),
        "no corner cut out against the border: {red:?}"
    );
}

#[test]
fn a_band_between_horizontal_borders_runs_to_the_strokes() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    Block::bordered().render(Rect::new(0, 0, COLS, ROWS), &mut buffer);
    let shade = Style::default().bg(RED);
    buffer.set_string(1, 1, "name", shade);
    buffer.set_string(1, 2, "task", shade);
    let mut band = ListBand::new(0..COLS, 1..3, (2, 23));
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band.clone()]);
    let red = solids(&quads, (200, 0, 0));
    // Each row's fill, run on to the left border's line too.
    let mut rows: Vec<(i32, u32)> = red.iter().map(|quad| (quad.y, quad.h)).collect();
    rows.sort_unstable();
    rows.dedup();
    assert_eq!(rows.len(), 2, "{red:?}");
    // Row 1 starts 18 px down; the stroke is half a cell above it.
    let start = top + 9;
    assert_eq!(rows[0], (start, 27), "up to the top stroke");
    let end = rows[1].0 + i32::try_from(rows[1].1).unwrap_or(i32::MAX);
    assert_eq!(end, start + 54, "down to the bottom stroke");

    let cells = buffer.content.clone();
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(
            &[band.clone()],
            metrics(),
            &cells,
            usize::from(COLS),
            plain,
            y,
        )
        .y
    };
    assert_eq!(at(9.0), 1, "the top stroke is the first row");
    assert_eq!(at(60.0), 2, "the bottom stroke is the last row");
}

#[test]
fn a_bands_lines_meet_at_a_pitch_of_part_of_a_pixel() {
    // Six rows under a stroke: four lines share their 108 px and the
    // stroke's 9, 29.25 px each.
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 7));
    buffer.set_string(0, 0, "─".repeat(usize::from(COLS)), Style::default());
    for y in 1..5 {
        buffer.set_string(
            0,
            y,
            " ".repeat(usize::from(COLS)),
            Style::default().bg(RED),
        );
    }
    let mut band = ListBand::new(0..COLS, 1..7, (4, 23));
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band]);
    let red = solids(&quads, (200, 0, 0));
    assert_eq!(red.len(), 4, "{red:?}");
    let bottom = |quad: &Quad| quad.y + i32::try_from(quad.h).unwrap_or(i32::MAX);
    assert_eq!(red[0].y, top + 9, "from the stroke");
    for pair in red.windows(2) {
        assert_eq!(
            bottom(pair[0]),
            pair[1].y,
            "no pixel between lines: {red:?}"
        );
    }
    assert_eq!(bottom(red[3]), top + 18 + 108, "to the band's foot");
}

mod centring;
mod heights;
mod led;
mod strokes;
mod views;
