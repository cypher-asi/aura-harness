//! A band led by a heading's row ([`ListBand::heads`] `[0]`) over rows of
//! another height: the head keeps a single-line row's share and the next
//! row starts at its bottom, as QUEUE's target row over its entries.

use super::*;

/// A list of two four-line items' lines (20 px nominal) led by a head
/// row 27 px tall, over the whole grid's 72 px.
fn led() -> ListBand {
    let mut band = ListBand::new(0..COLS, 0..ROWS, (3, 20));
    band.single = 27;
    band.heads = vec![0];
    band
}

#[test]
fn a_led_bands_head_keeps_its_share_and_the_next_row_starts_under_it() {
    let metrics = metrics();
    let band = led();
    let span = |k| band_row_span(&band, metrics, (&[], 0), k);
    // 27 + 20 + 20 = 67 px scaled to the band's 72.
    let scale = 72.0 / 67.0;
    let (top, bottom) = span(0);
    assert!(
        top.abs() < 0.01 && (bottom - 27.0 * scale).abs() < 0.01,
        "{top}..{bottom}"
    );
    let (next, end) = span(1);
    assert!((next - bottom).abs() < 0.01, "right under the head");
    assert!((end - next - 20.0 * scale).abs() < 0.01, "{next}..{end}");
    assert!((span(2).1 - 72.0).abs() < 0.01, "the rows fill the band");
}

#[test]
fn the_pointer_finds_the_row_under_it_through_the_head() {
    let bands = [led()];
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(&bands, metrics(), &[], 0, plain, y).y
    };
    assert_eq!(at(5.0), 0);
    assert_eq!(at(28.0), 0, "the bottom of the head");
    assert_eq!(at(30.0), 1, "the first row under it");
    assert_eq!(at(71.0), 2);
}
