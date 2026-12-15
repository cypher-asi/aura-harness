use super::*;

/// A box from 0 to 400 pixels, its text inset 20, in 10-pixel columns.
fn window(widest: f32, scroll: f32) -> CodeWindow {
    CodeWindow::new((0.0, 400.0), (20.0, 10.0), widest, scroll)
}

#[test]
fn a_block_that_fits_does_not_scroll_or_show_a_thumb() {
    let fits = window(360.0, 50.0);
    assert!(!fits.scrolls());
    assert_eq!(fits.scroll, 0.0, "kept at its start");
    assert_eq!(fits.origin(), 20.0);
    assert_eq!(fits.thumb(), None);
}

#[test]
fn the_scroll_is_kept_between_the_start_and_the_end_of_the_longest_line() {
    for (wanted, kept) in [(-30.0, 0.0), (0.0, 0.0), (140.0, 140.0), (900.0, 640.0)] {
        let long = window(1000.0, wanted);
        assert_eq!(long.overflow, 640.0);
        assert_eq!(long.scroll, kept, "{wanted}");
        assert_eq!(long.origin(), 20.0 - kept);
    }
    assert_eq!(window(1000.0, f32::NAN).scroll, 0.0);
}

#[test]
fn glyphs_are_cut_half_a_column_outside_the_text_area() {
    let long = window(1000.0, 0.0);
    assert_eq!(long.text, (20.0, 380.0));
    assert_eq!(long.clip, (15.0, 385.0));
}

#[test]
fn the_thumb_runs_from_the_start_of_the_track_to_its_end() {
    let start = window(1080.0, 0.0);
    let (x0, x1) = start.thumb().expect("a thumb");
    assert_eq!(x0, 20.0);
    assert!((x1 - x0 - 360.0 / 3.0).abs() < 0.01, "a third: {x1}");
    let end = window(1080.0, 720.0);
    let (_, x1) = end.thumb().expect("a thumb");
    assert!((x1 - 380.0).abs() < 0.01, "at the end: {x1}");
}

#[test]
fn a_very_long_line_keeps_a_thumb_to_grab() {
    let (x0, x1) = window(1_000_000.0, 0.0).thumb().expect("a thumb");
    assert_eq!(x1 - x0, 40.0, "four columns");
}

#[test]
fn dragging_the_thumb_its_whole_travel_scrolls_the_whole_overflow() {
    let long = window(1080.0, 0.0);
    let (overflow, travel) = (long.overflow, long.travel());
    assert_eq!(dragged(0.0, travel, (overflow, travel)), overflow);
    assert_eq!(
        dragged(0.0, travel / 2.0, (overflow, travel)),
        overflow / 2.0
    );
    assert_eq!(dragged(100.0, -1000.0, (overflow, travel)), 0.0);
    assert_eq!(dragged(100.0, 5.0, (overflow, 0.0)), 100.0, "nowhere to go");
}

#[test]
fn scrolls_are_kept_by_block_and_element() {
    let mut scrolls = CodeScrolls::default();
    assert!(scrolls.set((7, 2), 80.0, 100.0));
    assert!(!scrolls.set((7, 2), 80.0, 100.0), "already there");
    assert!(scrolls.set((7, 3), 500.0, 100.0));
    assert_eq!(scrolls.get(7, 2), 80.0);
    assert_eq!(scrolls.get(7, 3), 100.0, "kept to the end");
    assert_eq!(scrolls.get(8, 2), 0.0, "another block is at its start");
}

#[test]
fn the_thumbs_pill_is_centred_in_its_row() {
    assert_eq!(
        thumb_pill([10.0, 100.0, 50.0, 118.0]),
        [10.0, 106.0, 50.0, 112.0]
    );
}
