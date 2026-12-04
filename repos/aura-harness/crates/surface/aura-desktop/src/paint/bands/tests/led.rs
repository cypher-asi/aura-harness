//! A led band: its first row painted a single-line row's height, its
//! other rows sharing the rest, and a band with no lead as before.

use super::*;

/// A list of two rows led by a head row, over the whole grid: the head
/// 27 px, the rows four-line items' lines (20 px nominal).
fn led() -> ListBand {
    ListBand::new(0..COLS, 0..ROWS, (3, 20)).with_lead(27)
}

#[test]
fn a_led_bands_first_row_is_its_lead_and_the_next_starts_under_it() {
    let metrics = metrics();
    let span = |band: &ListBand, k| band_row_span(band, metrics, (&[], 0), k);
    assert_eq!(span(&led(), 0), (0.0, 27.0), "the head, a list row tall");
    // The two rows share the band's 72 px less the head's: 22.5 each.
    assert_eq!(span(&led(), 1), (27.0, 49.5));
    assert_eq!(span(&led(), 2), (49.5, 72.0));
    // Without a lead, the same band's rows share it all, as before.
    let unled = ListBand::new(0..COLS, 0..ROWS, (2, 27));
    assert_eq!(span(&unled, 0), (0.0, 36.0));
    assert_eq!(span(&band(), 1), (36.0, 72.0));
}

#[test]
fn the_pointer_finds_the_row_under_it_through_the_lead() {
    let bands = [led()];
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(&bands, metrics(), &[], 0, plain, y).y
    };
    assert_eq!(at(5.0), 0);
    assert_eq!(at(26.0), 0, "the bottom of the head");
    assert_eq!(at(28.0), 1, "the first row under it");
    assert_eq!(at(50.5), 2);
    assert_eq!(at(71.0), 2);
}

#[test]
fn a_led_bands_head_is_painted_its_own_height() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    buffer.set_string(0, 0, "  head  ", Style::default().bg(RED));
    buffer.set_string(0, 1, "  row one  ", Style::default().bg(BLUE));
    let mut band = led();
    band.capture(&buffer);
    band.cover(&buffer);
    let (quads, top) = paint(&buffer, &[band]);
    assert_eq!(fills(&quads, (200, 0, 0)), [(top, 27)], "the head");
    let row = fills(&quads, (0, 0, 200));
    assert_eq!(row.first().map(|r| r.0), Some(top + 27), "{row:?}");
}
