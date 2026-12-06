//! The chat's `↓ N lines below` on the line over a list docked under
//! the chat, and that list's header with `+N more` and its buttons right
//! under it: the list starts under the chat's line rather than on its
//! stroke, label or not, so a clear gap of window pixels parts the two
//! however the list is drawn, and the label coming or going moves
//! neither the list nor its rows.

use super::fold_motion::header_button;
use super::native_edges::{body, with_notes};
use super::support::{cell_of, cell_point, click_at};
use super::*;
use crate::geom::Size;
use aura_ui::events::QueuedItemView;
use aura_ui_terminal::ListBand;
use ratatui::layout::Position;
use std::ops::Range;

/// Scroll the chat up far enough for the label to show, and draw.
fn scroll_up(stage: &mut Stage) {
    stage.shell.tabs.front_mut().tui.scroll_up(60);
    stage.draw();
    stage.draw();
}

/// The band of the list right under the chat's bottom line.
fn docked(stage: &Stage) -> ListBand {
    let line = body(stage).bottom();
    let bands = stage.shell.tabs.front().tui.list_bands();
    let band = bands.iter().find(|band| band.rows.start == line + 1);
    band.cloned().expect("a list docked under the chat")
}

/// Where the band's first row starts, below the top of its first grid
/// row, in pixels: less than nothing when it reaches into the line.
fn first_row_top(stage: &Stage, band: &ListBand) -> f32 {
    let grid = (stage.shell.cells.as_slice(), usize::from(stage.shell.cols));
    crate::paint::band_row_span(band, stage.shell.metrics, grid, 0).0
}

/// The window's pixel rows, top down, from the middle of the label's row
/// to the middle of the header's, each with whether anything other than
/// the background is drawn across the label's columns.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn inked_rows(stage: &mut Stage, label: Position, columns: u16) -> Vec<(u32, bool)> {
    let left = cell_point(stage, label.x, label.y);
    let right = cell_point(stage, label.x + columns - 1, label.y);
    let header = cell_point(stage, label.x, label.y + 1);
    let half = stage.shell.metrics.cell.width / 2.0;
    let pixels = stage.pixels();
    let scene = stage.shell.frame(stage.now);
    let width = scene.width as usize;
    let background = scene.background;
    let (x0, x1) = ((left.x - half) as usize, (right.x + half) as usize);
    (left.y as u32..header.y as u32)
        .map(|y| {
            let inked = (x0..x1).any(|x| {
                let index = (y as usize * width + x) * 4;
                pixels
                    .get(index..index + 3)
                    .is_some_and(|pixel| pixel != &background[..3])
            });
            (y, inked)
        })
        .collect()
}

/// Assert the label is on the chat's bottom line, the docked list's
/// header right under it, the list starting under the labelled row, and
/// a blank pixel row between the label's text and the header's.
fn assert_clear(stage: &mut Stage, case: &str) {
    let label = cell_of(stage, "lines below").expect("the label shows");
    assert_eq!(label.y, body(stage).bottom(), "{case}: on the chat's line");
    let band = docked(stage);
    assert!(
        first_row_top(stage, &band) >= 0.0,
        "{case}: the list reaches into the labelled row"
    );
    let rows = inked_rows(stage, label, 12);
    let ink = |inked: bool| rows.iter().position(|&(_, on)| on == inked);
    let gap = ink(false).expect("the label's ink ends");
    let header = rows[gap..].iter().position(|&(_, on)| on);
    assert!(
        header.is_some_and(|blank| blank >= 2),
        "{case}: no gap between the label and the header: {rows:?}"
    );
}

#[test]
fn the_drawer_header_keeps_clear_of_the_lines_below_label() {
    let mut stage = with_notes(true);
    scroll_up(&mut stage);
    assert_clear(&mut stage, "the drawer open");
}

/// Where the docked list is: its grid rows, how many it drew, and where
/// each of its drawn rows, and the one under them, starts in pixels.
fn placed(stage: &Stage) -> (Range<u16>, u16, Vec<f32>) {
    let band = docked(stage);
    let grid = (stage.shell.cells.as_slice(), usize::from(stage.shell.cols));
    let metrics = stage.shell.metrics;
    let tops = (0..=band.shown)
        .map(|k| crate::paint::band_row_span(&band, metrics, grid, k).0)
        .collect();
    (band.rows.clone(), band.shown, tops)
}

/// The chat with 40 notes, eight messages queued under it.
fn with_queue() -> Stage {
    let mut stage = with_notes(false);
    let queue = (1..=8)
        .map(|id| QueuedItemView {
            id,
            text: format!("m{id}"),
            editable: true,
            urgent: false,
        })
        .collect();
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage.draw();
    stage
}

/// The drawer open, the drawer folded and the queue, each under the chat.
fn docked_cases() -> Vec<(&'static str, Stage)> {
    let mut folded = with_notes(true);
    let fold = header_button(&folded, "TO-DO", 0);
    click_at(&mut folded, fold);
    folded.pass(Duration::from_secs(2));
    folded.draw();
    assert!(cell_of(&folded, "Item 0").is_none(), "folded");
    vec![
        ("the drawer open", with_notes(true)),
        ("the drawer folded", folded),
        ("the queue", with_queue()),
    ]
}

#[test]
fn showing_the_label_moves_neither_the_docked_list_nor_its_rows() {
    for (case, mut stage) in docked_cases() {
        assert!(cell_of(&stage, "lines below").is_none(), "{case}: no label");
        let at_end = placed(&stage);
        assert!(
            at_end.2[0].abs() < 0.01,
            "{case}: under the bare line's row, not on its stroke: {at_end:?}"
        );
        scroll_up(&mut stage);
        stage.pass(Duration::from_secs(2));
        stage.draw();
        assert!(cell_of(&stage, "lines below").is_some(), "{case}: label");
        assert_eq!(placed(&stage), at_end, "{case}: the label moved the list");
    }
}

#[test]
fn a_folded_drawer_keeps_clear_of_the_label() {
    let mut stage = with_notes(true);
    let fold = header_button(&stage, "TO-DO", 0);
    click_at(&mut stage, fold);
    stage.pass(Duration::from_secs(2));
    stage.draw();
    assert!(cell_of(&stage, "Item 0").is_none(), "folded");
    scroll_up(&mut stage);
    stage.pass(Duration::from_secs(2));
    stage.draw();
    assert_clear(&mut stage, "the drawer folded");
}

#[test]
fn the_queue_under_the_chat_keeps_clear_of_the_label() {
    let mut stage = with_queue();
    scroll_up(&mut stage);
    assert!(cell_of(&stage, "more").is_some(), "+N more in the header");
    assert_clear(&mut stage, "the queue");
}

/// Down to a window that leaves the chat two rows over the drawer.
#[test]
fn a_short_window_keeps_the_label_and_the_header_apart() {
    for (width, height) in [(1200.0, 420.0), (1000.0, 480.0), (1400.0, 560.0)] {
        let mut stage = with_notes(true);
        stage.shell.resized(Size::new(width, height), 1.0);
        stage.draw();
        stage.draw();
        scroll_up(&mut stage);
        assert_clear(&mut stage, &format!("{width}x{height}"));
    }
}

/// Fold the list under the chat whose header reads `label` with its
/// toggle, and let the fold settle.
fn fold(stage: &mut Stage, label: &str) {
    let toggle = header_button(stage, label, 0);
    click_at(stage, toggle);
    stage.pass(Duration::from_secs(2));
    stage.draw();
}

/// The room the docked list's header leaves above its row, down from
/// the chat's stroke, and below it, up to its own bottom stroke, in
/// pixels: each stroke sits in the middle of its border row.
fn header_gaps(stage: &Stage) -> (f32, f32) {
    let band = docked(stage);
    let grid = (stage.shell.cells.as_slice(), usize::from(stage.shell.cols));
    let cell = stage.shell.metrics.cell.height;
    let (top, bottom) = crate::paint::band_row_span(&band, stage.shell.metrics, grid, 0);
    let rows = f32::from(band.rows.end - band.rows.start);
    let below = &stage.shell.shown_row(band.rows.end);
    let stroke = below.get(usize::from(band.columns.start));
    assert!(
        stroke.is_some_and(|cell| matches!(cell.symbol(), "├" | "└")),
        "the header's own bottom border under its band"
    );
    (top + cell / 2.0, rows * cell + cell / 2.0 - bottom)
}

#[test]
fn a_folded_list_under_the_chat_has_as_much_room_under_its_header_as_over() {
    let mut drawer = with_notes(true);
    fold(&mut drawer, "TO-DO");
    assert!(cell_of(&drawer, "Item 0").is_none(), "the drawer folded");
    let mut queue = with_queue();
    fold(&mut queue, "QUEUE");
    assert!(cell_of(&queue, "m1").is_none(), "the queue folded");
    for (case, stage) in [("the drawer", &drawer), ("the queue", &queue)] {
        let band = docked(stage);
        assert_eq!(band.rows.len(), 1, "{case}: its header alone");
        let (above, below) = header_gaps(stage);
        assert!(above > 0.0, "{case}: on the chat's stroke: {above}");
        assert!(
            (above - below).abs() <= 0.5,
            "{case}: {above} px over the header, {below} px under it"
        );
    }
}

#[test]
fn an_open_drawer_under_the_chat_still_reaches_its_bottom_stroke() {
    let stage = with_notes(true);
    let band = docked(&stage);
    assert!(band.clears_top && !band.clears_foot, "{band:?}");
    let (_, shown, tops) = placed(&stage);
    assert!(shown > 1, "the drawer open");
    assert!(tops[0].abs() < 0.01, "its header under the chat's line");
}
