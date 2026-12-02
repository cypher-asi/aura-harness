// Pixel heights of quads become row offsets.
#![allow(clippy::cast_possible_wrap)]

//! Every part of a list row sits centred in its line, at either list
//! pitch, whichever a painter drew first: the text, a status dot, a
//! spinner and a badge, each within a pixel of the line's centre, and the
//! highlight exactly over the line. One painter paints the same rows at
//! one pitch and then the other, as switching between a single-line list
//! and a two-line one does.

use super::*;
use aura_ui_terminal::animation::HELD_SPINNER_MARK;

/// One element of a row: its text and the columns it starts at.
const PARTS: [(&str, u16); 5] = [
    ("H", 1),
    ("●", 4),
    ("◐", 6),
    ("(P)", 8),
    (aura_ui::icon::Icon::Cloud.hosted(), 12),
];

/// A single-line list's line, and each line of a two-line item, in pixels
/// at the 14 pt grid.
const ONE_LINE: u16 = 27;
const TWO_LINES: u16 = 23;

/// Rows 0 and 1 holding every part on a highlight, rows 2 and 3 blank.
fn rows() -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    for y in 0..2 {
        buffer.set_string(
            0,
            y,
            " ".repeat(usize::from(COLS)),
            Style::default().bg(BLUE),
        );
        for (text, x) in PARTS {
            buffer.set_string(x, y, text, Style::default().fg(RED).bg(BLUE));
        }
    }
    buffer
}

/// A band `rows` grid rows tall, its first two rows drawn `line` pixels
/// before they share the band. A 27 px line over 3 rows fills them
/// exactly; a 23 px line over 4 rows grows to 36 so the band is full.
fn band(buffer: &Buffer, line: u16, rows: u16) -> ListBand {
    let mut band = ListBand::new(0..COLS, 0..rows, (2, line));
    band.capture(buffer);
    band.cover(buffer);
    band
}

/// The scene `painter` paints of `buffer` with `bands`, and the top of
/// the grid's first row.
fn paint_on(
    painter: &mut Painter,
    text: &mut TextSystem,
    buffer: &Buffer,
    bands: &[ListBand],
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
        content: &[],
        panes: &[],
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
    let quads = painter.paint_with(&view, text).quads.clone();
    let bar = tab_bar::height(&metrics);
    let area = Size::new(view.size.width, view.size.height - bar);
    let top = (bar + metrics.origin(area, COLS).y) as i32;
    (quads, top)
}

/// The top and bottom, below `line_top`, of the quads of `color` whose
/// left edge is in columns `x0..x1`.
fn extent(
    quads: &[Quad],
    (r, g, b): (u8, u8, u8),
    (x0, x1): (f32, f32),
    (line_top, line): (i32, i32),
) -> Option<(i32, i32)> {
    let inside = quads.iter().filter(|q| {
        q.color[..3] == [r, g, b]
            && (q.x as f32) >= x0
            && (q.x as f32) < x1
            && q.y < line_top + line
            && q.y + q.h as i32 > line_top
    });
    let spans: Vec<(i32, i32)> = inside
        .map(|q| (q.y - line_top, q.y + q.h as i32 - line_top))
        .collect();
    Some((
        spans.iter().map(|s| s.0).min()?,
        spans.iter().map(|s| s.1).max()?,
    ))
}

/// Check both drawn rows of `quads`, painted `line` pixels each from the
/// grid's top `top`: each part centred within a pixel, the highlight
/// exactly over the line.
fn assert_centred(quads: &[Quad], top: i32, line: u16, when: &str) {
    let cell = metrics().cell;
    let origin_x = quads
        .iter()
        .filter(|q| q.color[..3] == [0, 0, 200])
        .map(|q| q.x as f32)
        .fold(f32::MAX, f32::min);
    let line = i32::from(line);
    for k in 0..2 {
        let line_top = top + k * line;
        let centre = line as f32 / 2.0;
        for (text, x) in PARTS {
            let width = unicode_width::UnicodeWidthStr::width(text).max(1);
            let x0 = origin_x + f32::from(x) * cell.width - 1.0;
            let x1 = x0 + width as f32 * cell.width + 1.0;
            let (y0, y1) = extent(quads, (200, 0, 0), (x0, x1), (line_top, line))
                .unwrap_or_else(|| panic!("{when}: no {text:?} on line {k}"));
            let mid = (y0 + y1) as f32 / 2.0;
            assert!(
                (mid - centre).abs() <= 1.0,
                "{when}: {text:?} on line {k} spans {y0}..{y1}, centre {mid}, the line's {centre}"
            );
        }
        let highlight = extent(quads, (0, 0, 200), (origin_x, f32::MAX), (line_top, line));
        assert_eq!(
            highlight,
            Some((0, line)),
            "{when}: the highlight of line {k}"
        );
    }
}

#[test]
fn every_part_of_a_row_is_centred_whichever_pitch_was_painted_first() {
    let buffer = rows();
    for order in [[ONE_LINE, TWO_LINES], [TWO_LINES, ONE_LINE]] {
        let (mut painter, mut text) = (Painter::default(), TextSystem::new());
        for (at, line) in order.into_iter().enumerate() {
            let (rows, painted) = pitch_of(line);
            let (quads, top) = paint_on(
                &mut painter,
                &mut text,
                &buffer,
                &[band(&buffer, line, rows)],
            );
            let when = format!("{painted} px, painted {} after {:?}", at + 1, &order[..at]);
            assert_centred(&quads, top, painted, &when);
        }
    }
}

/// The grid rows and the painted line height of a nominal `line`.
fn pitch_of(line: u16) -> (u16, u16) {
    if line == ONE_LINE {
        (3, ONE_LINE)
    } else {
        (ROWS, 36)
    }
}

/// Rows 0 and 1 each holding the mark the desktop stamps a spinner's
/// frames into.
fn spinners() -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    for y in 0..2 {
        buffer.set_string(2, y, HELD_SPINNER_MARK, Style::default().fg(RED));
    }
    buffer
}

/// The spinner's frames light different dots of the same three rows, so
/// together they span its whole frame: that is what sits centred, on a
/// grid row as on a list's line at either pitch.
#[test]
fn the_spinner_turns_about_the_middle_of_its_line() {
    const GRID: u16 = 18;
    let buffer = spinners();
    for line in [GRID, ONE_LINE, TWO_LINES] {
        let (bands, painted) = if line == GRID {
            (Vec::new(), GRID)
        } else {
            let (rows, painted) = pitch_of(line);
            (vec![band(&buffer, line, rows)], painted)
        };
        let (mut painter, mut text) = (Painter::default(), TextSystem::new());
        let (_, top) = paint_on(&mut painter, &mut text, &buffer, &bands);
        let tall = i32::from(painted);
        for k in 0..2 {
            let line_top = top + k * tall;
            let mut spans = Vec::new();
            for frame in 0..10 {
                painter.apply_motion_with(frame, &mut text);
                let quads = &painter.scene().quads;
                spans.extend(extent(
                    quads,
                    (200, 0, 0),
                    (0.0, f32::MAX),
                    (line_top, tall),
                ));
            }
            assert_eq!(
                spans.len(),
                10,
                "{painted} px, line {k}: a spinner each frame"
            );
            let y0 = spans.iter().map(|s| s.0).min().unwrap_or_default();
            let y1 = spans.iter().map(|s| s.1).max().unwrap_or_default();
            let (mid, centre) = ((y0 + y1) as f32 / 2.0, tall as f32 / 2.0);
            assert!(
                (mid - centre).abs() <= 1.0,
                "{painted} px, line {k}: the spinner spans {y0}..{y1}, centre {mid}, the line's {centre}"
            );
        }
    }
}

#[test]
fn a_row_painted_at_one_pitch_is_built_anew_at_the_other() {
    let buffer = rows();
    let (mut painter, mut text) = (Painter::default(), TextSystem::new());
    paint_on(
        &mut painter,
        &mut text,
        &buffer,
        &[band(&buffer, ONE_LINE, 3)],
    );
    paint_on(
        &mut painter,
        &mut text,
        &buffer,
        &[band(&buffer, ONE_LINE, 3)],
    );
    assert_eq!(painter.built(), 0, "the same pitch reuses its rows");
    paint_on(
        &mut painter,
        &mut text,
        &buffer,
        &[band(&buffer, TWO_LINES, ROWS)],
    );
    assert!(painter.built() > 0, "another pitch builds its own");
}

#[test]
fn the_pointer_on_either_end_of_a_line_is_on_that_lines_row() {
    let buffer = rows();
    for line in [ONE_LINE, TWO_LINES] {
        let (rows, painted) = pitch_of(line);
        let bands = [band(&buffer, line, rows)];
        let tall = f32::from(painted);
        for k in 0..2u16 {
            for into in [0.5, tall - 0.5] {
                let y = f32::from(k) * tall + into;
                let plain = Position::new(3, (y / 18.0) as u16);
                let at = cell_in_bands(&bands, metrics(), &[], 0, plain, y);
                assert_eq!(at.y, k, "{painted} px, line {k}, {into} px into it");
            }
        }
    }
}
