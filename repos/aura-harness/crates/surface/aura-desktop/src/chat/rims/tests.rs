use super::*;
use ratatui::buffer::Buffer;

/// A grid 24 columns wide whose chat body is rows 1 to 3, inside the
/// border columns, with `above` on row 0 and `below` on row 4.
const BODY: Rect = Rect {
    x: 1,
    y: 1,
    width: 22,
    height: 3,
};

fn grid(above: &str, below: &str) -> Buffer {
    let side = format!("│{}│", " ".repeat(22));
    Buffer::with_lines([above, side.as_str(), side.as_str(), side.as_str(), below])
}

fn metrics() -> Metrics {
    Metrics::new(14.0)
}

fn rims(buffer: &Buffer) -> Rims {
    let grid = GridCells {
        cells: &buffer.content,
        cols: buffer.area.width,
    };
    Rims::of(BODY, &[BODY], grid, (Point::new(0.0, 0.0), &metrics()))
}

/// The pixels of grid row `row`, top and bottom.
fn row(row: u16) -> (f32, f32) {
    let [_, top, _, bottom] =
        pixels_of(Rect::new(0, row, 1, 1), (Point::new(0.0, 0.0), &metrics()));
    (top, bottom)
}

/// The stroke of a line across grid row `row`, top and bottom.
fn stroke(row: u16) -> (f32, f32) {
    let m = metrics();
    let cell = Rectangle::new(Point::new(0.0, f32::from(row) * m.cell.height), m.cell);
    horizontal_line('─', cell).expect("a line")
}

/// The window columns, in pixels, of grid columns `columns`.
#[allow(clippy::cast_possible_truncation)]
fn columns(columns: Range<u16>) -> (i32, i32) {
    let cells = Rect::new(columns.start, 0, columns.end - columns.start, 1);
    let [x0, _, x1, _] = pixels_of(cells, (Point::new(0.0, 0.0), &metrics()));
    (x0 as i32, x1 as i32)
}

fn ruled(left: char, label: &str, right: char) -> String {
    let rule = 22 - label.chars().count();
    let lead = rule / 2;
    format!(
        "{left}{}{label}{}{right}",
        "─".repeat(lead),
        "─".repeat(rule - lead)
    )
}

#[test]
#[allow(clippy::cast_possible_truncation)]
fn the_chat_reaches_to_the_border_lines_or_across_blank_rows() {
    let blank = " ".repeat(24);
    // (row above, row below, top, bottom)
    let cases = [
        (
            ruled('├', "", '┤'),
            ruled('└', "", '┘'),
            stroke(0).1,
            stroke(4).0,
        ),
        (
            ruled('├', "", '┤'),
            ruled('├', "", '┤'),
            stroke(0).1,
            stroke(4).0,
        ),
        (blank.clone(), blank.clone(), row(0).0, row(4).1),
        (blank, ruled('─', "", '─'), row(0).0, stroke(4).0),
    ];
    let (x0, x1) = columns(1..23);
    for (above, below, top, bottom) in cases {
        let rims = rims(&grid(&above, &below));
        assert_eq!((rims.top, rims.bottom), (top, bottom), "{above}\n{below}");
        let (body_top, body_bottom) = (row(1).0, row(3).1);
        let expected = vec![
            [x0, top as i32, x1, body_top as i32],
            [x0, body_bottom as i32, x1, bottom as i32],
        ];
        assert_eq!(rims.strips, expected, "{above}\n{below}");
        assert!(top < body_top && bottom > body_bottom);
    }
}

#[test]
fn the_label_on_the_bottom_line_stays_clear() {
    let label = " ↓ 3 lines below ";
    let below = ruled('└', label, '┘');
    let rims = rims(&grid(&ruled('├', "", '┤'), &below));
    assert_eq!(rims.bottom, stroke(4).0, "the rule each side of it");
    let start = u16::try_from(below.chars().position(|c| c == '↓').expect("a label") - 1)
        .expect("a column");
    let end = start + u16::try_from(label.chars().count()).expect("columns");
    let (label_x0, label_x1) = columns(start..end);
    #[allow(clippy::cast_possible_truncation)]
    let body_bottom = row(3).1 as i32;
    let under: Vec<_> = (rims.strips.iter())
        .filter(|strip| strip[1] >= body_bottom)
        .collect();
    assert_eq!(under.len(), 2, "a strip each side: {under:?}");
    for strip in under {
        assert!(
            strip[2] <= label_x0 || strip[0] >= label_x1,
            "{strip:?} under the label at {label_x0}..{label_x1}"
        );
    }
}

#[test]
fn a_row_of_text_or_no_grid_keeps_the_body_edges() {
    let body = (row(1).0, row(3).1);
    let text = format!("│{}│", "a".repeat(22));
    let rims = rims(&grid(&text, &text));
    assert_eq!((rims.top, rims.bottom), body);
    assert!(rims.strips.is_empty());

    let none = Rims::of(
        BODY,
        &[BODY],
        GridCells::default(),
        (Point::new(0.0, 0.0), &metrics()),
    );
    assert_eq!((none.top, none.bottom), body);
    assert!(none.strips.is_empty());
}

#[test]
fn only_the_columns_of_the_cells_open_on_the_edge_reach() {
    let buffer = grid(&ruled('├', "", '┤'), &ruled('└', "", '┘'));
    let grid = GridCells {
        cells: &buffer.content,
        cols: buffer.area.width,
    };
    // A menu covers the body's left half on its top row.
    let clip = [Rect::new(12, 1, 11, 1), Rect::new(1, 2, 22, 2)];
    let rims = Rims::of(BODY, &clip, grid, (Point::new(0.0, 0.0), &metrics()));
    let (x0, x1) = columns(12..23);
    let (full0, full1) = columns(1..23);
    let lefts: Vec<_> = rims.strips.iter().map(|s| (s[0], s[2])).collect();
    assert_eq!(lefts, vec![(x0, x1), (full0, full1)]);
}
