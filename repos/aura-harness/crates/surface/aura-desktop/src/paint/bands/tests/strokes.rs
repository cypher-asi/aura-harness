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
