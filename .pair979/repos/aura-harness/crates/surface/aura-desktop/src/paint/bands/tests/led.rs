//! A band led by a heading's row ([`ListBand::heads`] `[0]`) over rows of
//! another height: the head keeps a single-line row's share and the next
//! row starts at its bottom; with a lead ([`ListBand::lead`]) the head
//! keeps that height, unscaled, as every panel's first heading does.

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

/// [`led`] with its first heading leading it at 27 px, unscaled.
fn leading() -> ListBand {
    let mut band = led();
    band.lead = Some(27);
    band
}

#[test]
fn a_leading_heading_keeps_its_own_height_and_the_rest_fill_the_band() {
    let metrics = metrics();
    let band = leading();
    let span = |k| band_row_span(&band, metrics, (&[], 0), k);
    let (top, bottom) = span(0);
    assert!(
        top.abs() < 0.01 && (bottom - 27.0).abs() < 0.01,
        "exactly the lead: {top}..{bottom}"
    );
    // The two 20 px lines share the band's other 45 px.
    let (next, end) = span(1);
    assert!((next - 27.0).abs() < 0.01, "right under the head");
    assert!((end - next - 22.5).abs() < 0.01, "{next}..{end}");
    assert!((span(2).1 - 72.0).abs() < 0.01, "the rows fill the band");
}

#[test]
fn the_lead_is_the_same_whatever_the_rows_under_it() {
    let metrics = metrics();
    let head = |band: &ListBand| band_row_span(band, metrics, (&[], 0), 0);
    let mut two_line = ListBand::new(0..COLS, 0..ROWS, (2, 23));
    two_line.single = 27;
    two_line.heads = vec![0];
    two_line.lead = Some(27);
    let mut flat = ListBand::new(0..COLS, 0..ROWS, (ROWS, 18));
    flat.heads = vec![0, 2];
    flat.lead = Some(27);
    let want = head(&leading());
    assert_eq!(head(&two_line), want, "a two-line list's");
    assert_eq!(head(&flat), want, "a document's");
    // Without the lead, the same heading moves with its band's rows.
    assert_ne!(head(&led()), want);
}

#[test]
fn the_pointer_finds_the_row_under_it_through_a_lead() {
    let bands = [leading()];
    let at = |y: f32| {
        let plain = Position::new(3, (y / 18.0) as u16);
        cell_in_bands(&bands, metrics(), &[], 0, plain, y).y
    };
    assert_eq!(at(26.0), 0, "the bottom of the head");
    assert_eq!(at(28.0), 1, "the first row under it");
    assert_eq!(at(71.0), 2);
}
