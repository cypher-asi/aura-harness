//! The chat's `↓ N lines below` on the line over a list docked under
//! the chat, and that list's header with `+N more` and its buttons right
//! under it: the list starts under the labelled row rather than on its
//! stroke, so a clear gap of window pixels parts the two however the
//! list is drawn, and at the chat's end, with no label, it runs up to the
//! stroke as before.

use super::fold_motion::header_button;
use super::native_edges::{body, with_notes};
use super::support::{cell_of, cell_point, click_at};
use super::*;
use crate::geom::Size;
use aura_ui::events::QueuedItemView;
use aura_ui_terminal::ListBand;
use ratatui::layout::Position;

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

#[test]
fn at_the_chats_end_the_drawer_still_runs_up_to_the_line() {
    let stage = with_notes(true);
    assert!(cell_of(&stage, "lines below").is_none(), "no label");
    let band = docked(&stage);
    assert!(
        first_row_top(&stage, &band) < 0.0,
        "the list reaches into the bare line"
    );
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
