//! The accent of a panel's tab bar swiping from the tab shown to the one
//! a key shows, on a pinned clock: its start, its middle, its end, and a
//! second switch partway through.

use super::*;
use crate::animation::ACCENT_SWIPE;
use ratatui::buffer::Buffer;
use std::time::{Duration, Instant};

const WIDTH: u16 = 160;

/// Show the record panel's tab numbered `digit`: 1 KERNEL, 2 MEMBERS,
/// 3 POLICIES.
fn alt(app: &mut crate::App, digit: char) {
    use crate::app::{PaneTab, RecordsTab};
    let index = digit.to_digit(10).and_then(|d| d.checked_sub(1)).unwrap();
    let tab = RecordsTab::ALL[usize::try_from(index).unwrap()];
    app.select_pane_tab(PaneTab::Records(tab));
}

/// The screen drawn at `at`.
fn frame_at(app: &mut crate::App, at: Instant) -> Buffer {
    app.set_frame_time(Some(at));
    render_buffer(app, WIDTH)
}

/// The columns of the record bar's top edge in the accent.
fn lit(buffer: &Buffer) -> Vec<u16> {
    let (label, row) = label_of_any(buffer);
    let y = row - 1;
    let accent = test_theme().colors.success;
    let left = (0..=label)
        .rev()
        .find(|&x| buffer[(x, y)].symbol() == "┌")
        .expect("the record bar's left corner");
    let right = (label..buffer.area.width)
        .find(|&x| buffer[(x, y)].symbol() == "┐")
        .expect("the record bar's right corner");
    (left..=right)
        .filter(|&x| buffer[(x, y)].fg == accent)
        .collect()
}

/// The column and row of the record bar's first label, however wide it
/// is drawn.
fn label_of_any(buffer: &Buffer) -> (u16, u16) {
    (0..buffer.area.height)
        .find_map(|y| {
            ["KERNEL", "KRN"]
                .iter()
                .find_map(|label| find_cell(buffer, y, label))
                .map(|(x, _)| (x, y))
        })
        .expect("the record bar")
}

/// The columns of a tab at rest on `digit`'s tab: drawn after it settled.
fn resting(app: &mut crate::App, digit: char, at: Instant) -> Vec<u16> {
    alt(app, digit);
    app.settle_tab_swipes();
    lit(&frame_at(app, at))
}

fn is_run(columns: &[u16]) -> bool {
    columns.windows(2).all(|pair| pair[1] == pair[0] + 1)
}

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn a_key_swipes_the_accent_from_the_old_tab_to_the_new_one() {
    let t0 = Instant::now();
    let mut app = crate::App::new();
    let projects = resting(&mut app, '2', t0);
    let channels = resting(&mut app, '1', t0);
    assert!(is_run(&channels) && is_run(&projects));
    assert_eq!(channels.last(), projects.first(), "they share a divider");

    alt(&mut app, '2');
    assert_eq!(lit(&frame_at(&mut app, t0)), channels, "the start");
    assert!(app.take_redraw(), "the swipe asks for the next frame");

    let middle = lit(&frame_at(&mut app, t0 + ms(40)));
    assert!(is_run(&middle), "one run: {middle:?}");
    assert!(middle[0] > channels[0], "KERNEL drains: {middle:?}");
    assert!(middle.contains(&projects[0]), "no gap at the divider");
    assert!(middle.last() < projects.last(), "MEMBERS fills: {middle:?}");
    assert!(app.take_redraw());

    let end = lit(&frame_at(&mut app, t0 + ACCENT_SWIPE));
    assert_eq!(end, projects, "the end");
    let _ = app.take_redraw();
    frame_at(&mut app, t0 + ACCENT_SWIPE + ms(16));
    assert!(!app.tabs_swiping(), "at rest");
}

#[test]
fn a_switch_during_a_swipe_goes_on_from_where_the_accent_is() {
    let t0 = Instant::now();
    let mut app = crate::App::new();
    let roster = resting(&mut app, '3', t0);
    let channels = resting(&mut app, '1', t0);

    alt(&mut app, '3');
    frame_at(&mut app, t0);
    let midway = t0 + ms(30);
    let before = lit(&frame_at(&mut app, midway));
    alt(&mut app, '2');
    let after = lit(&frame_at(&mut app, midway));
    assert_eq!(before, after, "the second key does not jump");
    assert!(before[0] > channels[0], "{before:?}");

    let projects = lit(&frame_at(&mut app, midway + ACCENT_SWIPE));
    assert!(projects[0] > channels[0] && projects.last() < roster.last());
    assert_eq!(projects.first(), channels.last(), "back on MEMBERS");
}
