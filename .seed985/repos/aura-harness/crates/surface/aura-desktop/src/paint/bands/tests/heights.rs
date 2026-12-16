//! A heading and the pinned row are painted a single-line row tall,
//! whatever the items' lines are, and every row of the band is scaled by
//! one factor so the band, its pinned row included, is exactly full.

use super::*;

/// Paint row `y` of `buffer` across the grid in `color`.
fn shade(buffer: &mut Buffer, y: u16, color: TermColor) {
    let blank = " ".repeat(usize::from(COLS));
    buffer.set_string(0, y, blank, Style::default().bg(color));
}

/// The bottom of `quad`.
fn bottom(quad: &Quad) -> i32 {
    quad.y + i32::try_from(quad.h).unwrap_or(i32::MAX)
}

#[test]
fn a_heading_in_a_two_line_band_is_as_tall_as_a_single_line_row() {
    // A heading, then two two-line items, over seven rows.
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 7));
    shade(&mut buffer, 0, BLUE);
    for y in 1..5 {
        shade(&mut buffer, y, RED);
    }
    let pitch = metrics().list_pitch();
    let mut band = ListBand::new(0..COLS, 0..7, (5, pitch.tall(2)));
    band.single = pitch.tall(1);
    band.heads = vec![0];
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band]);
    let head = solids(&quads, (0, 0, 200));
    let lines = solids(&quads, (200, 0, 0));
    assert_eq!((head.len(), lines.len()), (1, 4), "{head:?} {lines:?}");
    // 126 px for 27 + 4 * 23 = 119 nominal: each scaled by 126 / 119.
    assert_eq!(head[0].y, top);
    assert_eq!(head[0].h, 29, "27 px scaled, not a 23 px line");
    assert_eq!(bottom(head[0]), lines[0].y, "the item starts under it");
    for line in &lines {
        assert!((24..=25).contains(&line.h), "23 px scaled: {line:?}");
    }
    for pair in lines.windows(2) {
        assert_eq!(bottom(pair[0]), pair[1].y, "no pixel between lines");
    }
    assert_eq!(bottom(lines[3]), top + 126, "the band is full");
}

/// A list of two single-line items over grid rows 1 to 3, its pinned row
/// on row 4, with or without strokes on rows 0 and 5.
fn pinned_list(strokes: bool) -> (Buffer, ListBand) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 6));
    if strokes {
        for y in [0, 5] {
            buffer.set_string(0, y, "─".repeat(usize::from(COLS)), Style::default());
        }
    }
    shade(&mut buffer, 1, BLUE);
    shade(&mut buffer, 2, BLUE);
    shade(&mut buffer, 4, RED);
    let pitch = metrics().list_pitch();
    let mut band = ListBand::new(0..COLS, 1..4, (2, pitch.tall(1)));
    band.pinned = true;
    band.capture(&buffer);
    band.cover(&buffer);
    (buffer, band)
}

#[test]
fn the_pinned_row_is_as_tall_as_the_rows_above_it_with_a_border_under_it() {
    let (buffer, band) = pinned_list(true);
    let (quads, top) = paint(&buffer, &[band]);
    let items = solids(&quads, (0, 0, 200));
    let pinned = solids(&quads, (200, 0, 0));
    assert_eq!((items.len(), pinned.len()), (2, 1), "{items:?} {pinned:?}");
    // From the top stroke (9 px into row 0) to the bottom one (9 px into
    // row 5): 90 px for three 27 px rows, 30 each.
    assert_eq!(items[0].y, top + 9);
    assert!(items.iter().all(|item| item.h == 30), "{items:?}");
    assert_eq!(bottom(items[1]), pinned[0].y, "right under the items");
    assert_eq!(pinned[0].h, 30, "as tall as an item");
    assert_eq!(bottom(pinned[0]), top + 99, "down to the stroke");
}

#[test]
fn the_pinned_row_is_as_tall_as_the_rows_above_it_with_no_border() {
    let (buffer, band) = pinned_list(false);
    let (quads, top) = paint(&buffer, &[band]);
    let items = solids(&quads, (0, 0, 200));
    let pinned = solids(&quads, (200, 0, 0));
    assert_eq!((items.len(), pinned.len()), (2, 1), "{items:?} {pinned:?}");
    // Rows 1 to 4, 72 px, for three 27 px rows: 24 each.
    assert_eq!(items[0].y, top + 18);
    assert!(items.iter().all(|item| item.h == 24), "{items:?}");
    assert_eq!(bottom(items[1]), pinned[0].y);
    assert_eq!(pinned[0].h, 24, "as tall as an item, not a grid row");
    assert_eq!(bottom(pinned[0]), top + 90);
}

#[test]
fn the_pointer_on_the_pinned_row_is_on_it() {
    let (buffer, band) = pinned_list(true);
    let cells = buffer.content.clone();
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(
            std::slice::from_ref(&band),
            metrics(),
            &cells,
            usize::from(COLS),
            plain,
            y,
        )
        .y
    };
    assert_eq!(at(10.0), 1, "the top stroke is the first item");
    assert_eq!(at(9.0 + 30.0 + 5.0), 2, "the second item");
    assert_eq!(at(9.0 + 60.0 + 2.0), 4, "the pinned row, over grid row 3");
    assert_eq!(at(95.0), 4, "the stroke under it is the pinned row");
}

#[test]
fn a_menu_over_the_pinned_row_stays_where_the_grid_has_it() {
    let (mut buffer, mut band) = pinned_list(true);
    buffer.set_string(4, 4, "menu", Style::default().bg(TermColor::Rgb(0, 200, 0)));
    band.cover(&buffer);
    assert!(band.is_covered(5, 4), "the pinned row's cover is recorded");
    let (quads, top) = paint(&buffer, &[band]);
    let menu = solids(&quads, (0, 200, 0));
    assert_eq!(menu.len(), 1, "{menu:?}");
    assert_eq!(
        (menu[0].y, menu[0].h),
        (top + 72, 18),
        "a grid row, unstretched"
    );
}

/// A two-line list over ten grid rows, 180 px, led by a heading, with
/// headings on `heads` too, keeping its pitch or not.
fn kept(heads: &[u16], keeps_pitch: bool) -> ListBand {
    let pitch = metrics().list_pitch();
    let mut band = ListBand::new(0..COLS, 0..10, (6, pitch.tall(2)));
    band.single = pitch.tall(1);
    band.heads = [0].iter().chain(heads).copied().collect();
    band.lead = Some(pitch.tall(1));
    band.keeps_pitch = keeps_pitch;
    band
}

#[test]
fn headings_coming_in_lower_down_move_no_row_above_them_when_the_band_keeps_its_pitch() {
    let metrics = metrics();
    // Where rows 0 to 3 start: row 3 is the first heading that comes in.
    let tops = |band: &ListBand| -> Vec<f32> {
        (0..4)
            .map(|k| band_row_span(band, metrics, (&[], 0), k).0)
            .collect()
    };
    // Opening a section under row 3 brings headings in on rows 3 and 4.
    let (folded, opened) = (kept(&[], true), kept(&[3, 4], true));
    assert_eq!(
        tops(&folded),
        tops(&opened),
        "rows 0 to 3 start where they did"
    );
    let moved = (kept(&[], false), kept(&[3, 4], false));
    assert_ne!(
        tops(&moved.0),
        tops(&moved.1),
        "a band that fills moves them"
    );
    // Without headings under the lead the rows fill the band; with them
    // they run past its foot, which the grid row under it starts on.
    let end = |band: &ListBand| band_row_span(band, metrics, (&[], 0), 5).1;
    assert!((end(&folded) - 180.0).abs() < 0.01, "{}", end(&folded));
    assert!(end(&opened) > 180.0, "{}", end(&opened));
    let under = |band: ListBand| row_top(&[band], metrics, (&[], 0), 3, 10);
    assert_eq!(
        under(opened.clone()),
        180,
        "the row under starts at the foot"
    );
    let bottom = Position::new(3, 9);
    let row = cell_in_bands(&[opened], metrics, &[], 0, bottom, 179.0).y;
    assert!(row < 6, "the foot is a drawn row: {row}");
}

#[test]
fn a_band_keeping_its_pitch_shows_no_row_in_part_at_its_foot() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 10));
    for y in 0..6 {
        shade(&mut buffer, y, RED);
    }
    let mut band = kept(&[3, 4], true);
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band]);
    let rows = solids(&quads, (200, 0, 0));
    assert!(
        !rows.is_empty() && rows.len() < 6,
        "the last row is cut: {rows:?}"
    );
    for row in &rows {
        assert!(bottom(row) <= top + 180, "inside the band: {row:?}");
        assert!(row.h >= 23, "a whole row, not a sliver: {row:?}");
    }
}
