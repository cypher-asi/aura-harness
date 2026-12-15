//! Where a fold moves the rows around a band between two border strokes,
//! as the drawers under the chat are: the strokes keep a pixel of their
//! own rows on each side, and the rows under the band start where its
//! drawn rows end, whether or not it left rows blank under them.

use super::*;

/// A box over rows 0 to 4 of an eight-row grid, its inside rows 1 to 3 a
/// band of two-line rows, `shown` of them drawn in.
fn boxed(shown: u16) -> (Buffer, ListBand) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 8));
    Block::bordered().render(Rect::new(0, 0, COLS, 5), &mut buffer);
    let mut band = ListBand::new(0..COLS, 1..4, (shown, 23));
    band.single = 27;
    band.capture(&buffer);
    band.cover(&buffer);
    (buffer, band)
}

fn tops(buffer: &Buffer, band: &ListBand) -> Vec<i32> {
    let grid = (buffer.content.as_slice(), usize::from(COLS));
    (0..=6)
        .map(|y| row_top(std::slice::from_ref(band), metrics(), grid, 3, y))
        .collect()
}

#[test]
fn the_strokes_around_a_band_keep_their_rows_whatever_it_drew() {
    // Grid rows 18 px: the top stroke at 9, the bottom one at 81.
    for shown in [2, 3] {
        let (buffer, band) = boxed(shown);
        let tops = tops(&buffer, &band);
        assert_eq!(tops[0], 0, "{shown}: the top stroke's row");
        assert_eq!(tops[1], 10, "{shown}: a pixel under the top stroke");
        assert_eq!(tops[4], 80, "{shown}: a pixel over the bottom stroke");
        assert_eq!(tops[5..], [90, 108], "{shown}: the grid under the box");
        if shown == 2 {
            assert_eq!(tops[3], 80, "a blank row has no height");
        }
    }
}

/// [`boxed`] with `label` written on grid row `row` of the box, as the
/// chat writes `↓ 3 lines below` on the line over the drawers.
fn labelled(shown: u16, row: u16, label: &str) -> (Buffer, ListBand) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 8));
    Block::bordered().render(Rect::new(0, 0, COLS, 5), &mut buffer);
    buffer.set_string(4, row, label, Style::default());
    let mut band = ListBand::new(0..COLS, 1..4, (shown, 23));
    band.single = 27;
    band.capture(&buffer);
    band.cover(&buffer);
    (buffer, band)
}

#[test]
fn a_band_stops_short_of_a_border_holding_text() {
    let label = " ↓ 3 below ";
    // Text on the top border: the band starts at that row's bottom edge,
    // a whole row under the text's middle, and still reaches the bare
    // stroke under it.
    let (buffer, band) = labelled(3, 0, label);
    let top = tops(&buffer, &band);
    assert_eq!(top[1], 18, "under the labelled row, not on its stroke");
    assert_eq!(top[4], 80, "a pixel over the bare bottom stroke");

    // Text on the bottom border: the band reaches the bare top stroke and
    // ends where the labelled row starts.
    let (buffer, band) = labelled(3, 4, label);
    let bottom = tops(&buffer, &band);
    assert_eq!(bottom[1], 10, "a pixel under the bare top stroke");
    assert_eq!(bottom[4], 72, "over the labelled row, not on its stroke");
    assert_eq!(bottom[5..], [90, 108], "the grid under the box");
}

#[test]
fn junctions_on_a_border_are_still_a_bare_stroke() {
    let (buffer, band) = labelled(3, 0, "┬──┴");
    assert_eq!(
        tops(&buffer, &band)[1],
        10,
        "on the stroke, as with no junction"
    );
}

#[test]
fn a_band_that_clears_its_top_stops_under_a_bare_stroke_too() {
    let (buffer, mut band) = boxed(3);
    band.clears_top = true;
    let bare = tops(&buffer, &band);
    assert_eq!(bare[1], 18, "under the top stroke's row, not on its stroke");
    assert_eq!(bare[4], 80, "a pixel over the bare bottom stroke");
    let (buffer, mut band) = labelled(3, 0, " ↓ 3 below ");
    band.clears_top = true;
    assert_eq!(tops(&buffer, &band), bare, "the label moves no row");
}

/// A box over rows 0 to 2 of an eight-row grid, its one inside row a
/// band holding a lone leading heading, as a drawer folded to its header
/// under the chat is, clearing its top.
fn folded(clears_foot: bool) -> (Buffer, ListBand) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 8));
    Block::bordered().render(Rect::new(0, 0, COLS, 3), &mut buffer);
    let mut band = ListBand::new(0..COLS, 1..2, (1, 23));
    band.single = 27;
    band.heads = vec![0];
    band.lead = Some(27);
    band.clears_top = true;
    band.clears_foot = clears_foot;
    band.capture(&buffer);
    (buffer, band)
}

/// Where `band`'s first row is painted, in pixels from the grid's top.
fn header_span(buffer: &Buffer, band: &ListBand) -> (f32, f32) {
    let grid = (buffer.content.as_slice(), usize::from(COLS));
    let (top, bottom) = band_row_span(band, metrics(), grid, 0);
    let start = f32::from(band.rows.start) * 18.0;
    (start + top, start + bottom)
}

#[test]
fn a_band_that_clears_its_foot_sits_midway_between_the_strokes() {
    // Grid rows 18 px: the top stroke at 9, the bottom one at 45.
    let (buffer, band) = folded(true);
    let (top, bottom) = header_span(&buffer, &band);
    assert!(
        (top - 18.0).abs() < 0.01,
        "under the top stroke's row: {top}"
    );
    assert!(
        (bottom - 36.0).abs() < 0.01,
        "over the bottom one's: {bottom}"
    );
    assert!(((top - 9.0) - (45.0 - bottom)).abs() < 0.01, "equal gaps");

    // Without it the band still reaches into the bare bottom stroke.
    let (buffer, band) = folded(false);
    let (top, bottom) = header_span(&buffer, &band);
    assert!((top - 18.0).abs() < 0.01, "{top}");
    assert!(
        (bottom - 45.0).abs() < 0.01,
        "on the bottom stroke: {bottom}"
    );
}
