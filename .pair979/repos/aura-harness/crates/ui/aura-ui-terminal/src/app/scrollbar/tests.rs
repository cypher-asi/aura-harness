//! The thumb's place on its track, as ratatui draws it and as a drag
//! maps it back.

use super::*;
use ratatui::widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget};

fn on_track(total: usize, visible: usize, first: usize, track: u16) -> ScrollbarArea {
    ScrollbarArea {
        target: ScrollTarget::Chat,
        track: Rect::new(9, 2, 1, track),
        total,
        visible,
        first,
        last: total - visible,
        open: track,
        margin: 0,
    }
}

fn bar(total: usize, visible: usize, first: usize) -> ScrollbarArea {
    on_track(total, visible, first, 10)
}

/// The thumb ratatui draws for `bar`, set up as the renderer sets up
/// the chat's scrollbar: its first row and length.
fn drawn_thumb(bar: &ScrollbarArea) -> (usize, usize) {
    let area = Rect::new(0, 0, 1, bar.track.height);
    let mut buffer = Buffer::empty(area);
    let mut state = ScrollbarState::new(bar.total - bar.visible + 1)
        .position(bar.first)
        .viewport_content_length(bar.visible);
    Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(Some("│"))
        .thumb_symbol("┃")
        .render(area, &mut buffer, &mut state);
    let rows: Vec<usize> = (0..bar.track.height)
        .filter(|&y| buffer[(0, y)].symbol() == "┃")
        .map(usize::from)
        .collect();
    (rows[0], rows.len())
}

#[test]
fn the_thumb_spans_the_visible_share_of_the_track() {
    assert_eq!(bar(100, 10, 0).thumb(), (0, 1));
    assert_eq!(bar(20, 10, 0).thumb(), (0, 5));
    assert_eq!(bar(20, 10, 10).thumb(), (5, 5));
    assert_eq!(bar(1000, 10, 990).thumb(), (9, 1));
}

#[test]
fn the_blank_columns_left_of_the_track_take_hold_of_it_up_to_the_reach() {
    // The track is column 9, rows 2 to 11; the bottom three rows are
    // covered by a list.
    let covered = |margin| ScrollbarArea {
        margin,
        open: 7,
        ..bar(100, 10, 0)
    };
    let columns = |bar: ScrollbarArea, row| -> Vec<u16> {
        (0..=20).filter(|&column| bar.covers(column, row)).collect()
    };
    assert_eq!(columns(covered(0), 2), [9], "the track alone");
    assert_eq!(columns(covered(1), 2), [8, 9], "a column of padding");
    assert_eq!(columns(covered(REACH), 5), [7, 8, 9]);
    assert_eq!(
        columns(covered(12), 8),
        [7, 8, 9],
        "no further than the reach"
    );
    for margin in [0, 1, REACH, 12] {
        let bar = covered(margin);
        assert!(columns(bar, 1).is_empty(), "above the track");
        assert!(columns(bar, 9).is_empty(), "under the list");
        assert!(columns(bar, 12).is_empty(), "below the track");
    }
    let edge = ScrollbarArea {
        track: Rect::new(0, 0, 1, 10),
        margin: REACH,
        ..bar(100, 10, 0)
    };
    assert_eq!(columns(edge, 0), [0], "nothing left of the screen");
}

#[test]
fn the_thumb_is_where_ratatui_draws_it() {
    for track in [4, 10, 23] {
        for visible in 1..=usize::from(track) {
            for total in (visible + 1..=visible + 30).chain([997, 25_000]) {
                let last = total - visible;
                let step = (last / 31).max(1);
                for first in (0..=last).step_by(step).chain([last]) {
                    let bar = on_track(total, visible, first, track);
                    assert_eq!(bar.thumb(), drawn_thumb(&bar), "{bar:?}");
                }
            }
        }
    }
}

#[test]
fn the_thumbs_top_maps_back_to_the_first_row_clamped() {
    let cases = [(0, 0), (5, 10), (3, 6), (9, 10), (40, 10)];
    for (top, first) in cases {
        assert_eq!(bar(20, 10, 0).first_at(top), first, "top {top}");
    }
    // A track row stands for two list rows here, so a drawn thumb
    // maps back to within one of where it was.
    for first in 0..=10 {
        let drawn = bar(20, 10, first);
        assert!(drawn.first_at(drawn.thumb().0).abs_diff(first) <= 1);
    }
}

#[test]
fn a_thumb_at_either_end_shows_that_end_of_a_long_list() {
    // Its last track row stands for rows 850 to 990 of this one.
    let long = bar(1000, 10, 0);
    assert_eq!(long.lowest_top(), 9);
    assert_eq!(long.first_at(9), 990, "the end, not row 900");
    assert_eq!(long.first_at(8), 800);
    for track in [3, 10, 37] {
        for visible in [1, 3, usize::from(track)] {
            for total in [visible + 1, 23, 100, 999, 5000, 100_000] {
                let Some(last) = total.checked_sub(visible).filter(|&last| last > 0) else {
                    continue;
                };
                let bar = on_track(total, visible, 0, track);
                let lowest = bar.lowest_top();
                assert_eq!(bar.first_at(0), 0, "{bar:?}");
                assert_eq!(bar.first_at(lowest), last, "{bar:?}");
                assert_eq!(bar.first_at(usize::from(track) + 5), last, "{bar:?}");
                let firsts: Vec<usize> = (0..=lowest).map(|top| bar.first_at(top)).collect();
                assert!(firsts.is_sorted(), "{bar:?}: {firsts:?}");
                if total < usize::from(track) {
                    // Track rows outnumber list rows, so some share one.
                    continue;
                }
                // Every row the thumb rests on maps back to a first
                // row it is drawn on.
                for (top, &first) in firsts.iter().enumerate() {
                    let shown = ScrollbarArea { first, ..bar };
                    assert_eq!(shown.thumb().0, top, "{bar:?} from {top}");
                }
            }
        }
    }
}

#[test]
fn a_file_whose_end_wraps_scrolls_to_its_last_page() {
    // Long lines at the end leave fewer of them on the last page than
    // are on screen now, so its first line is past `total - visible`.
    let file = ScrollbarArea {
        target: ScrollTarget::Detail,
        last: 95,
        ..bar(100, 10, 0)
    };
    assert_eq!(file.first_at(file.lowest_top()), 95);
    assert_eq!(file.first_at(30), 95, "past the track");
}
