//! QUEUE's scrollbar in the desktop window: the thumb on the right
//! column's border drags the list rather than pressing the entry under
//! it, and the window's right edge, which resizes it, stays clear of it.

use super::queue_menu::channel_queue_stage;
use super::support::cell_point;
use super::*;

/// `#zode` on QUEUE with more merges than fit.
fn long_queue() -> Stage {
    use aura_ui::events::{MergeEntryView, MergeQueueView, MergeStateView};
    channel_queue_stage(MergeQueueView {
        target: "main".into(),
        entries: (0..20)
            .map(|n| MergeEntryView {
                id: format!("q{}", 20 - n),
                branch: format!("aura/entry-{n:02}"),
                head: "a1b2c3d".into(),
                state: MergeStateView::Merged,
                queued_at: "2026-12-01T12:00:00Z".into(),
                ..MergeEntryView::default()
            })
            .collect(),
        ..MergeQueueView::default()
    })
}

/// The side panel's right border column and the rows of its thumb.
fn thumb(stage: &Stage) -> (u16, Vec<u16>) {
    let tui = &stage.shell.tabs.front().tui;
    let side = tui.pane_chrome().iter().find(|c| c.pane == Pane::Side);
    let area = side.expect("the side panel has a bar").area;
    let column = area.right() - 1;
    let rows = (0..stage.shell.rows)
        .filter(|&row| {
            let cells = stage.shell.shown_row(row);
            cells
                .get(usize::from(column))
                .is_some_and(|cell| cell.symbol() == "┃")
        })
        .collect();
    (column, rows)
}

#[test]
fn queues_scrollbar_drags_the_list_and_opens_nothing() {
    let mut stage = long_queue();
    assert!(stage.shell.text().contains("entry-00"), "the newest on top");
    let (column, rows) = thumb(&stage);
    let top = *rows.first().expect("QUEUE overflows, so it has a thumb");

    // The pointer on the thumb is the scrollbar's, not the window edge's.
    let bar = tab_bar::height(&stage.shell.metrics);
    let on_thumb = cell_point(&stage, column, top);
    stage.shell.pointer_moved(on_thumb);
    assert_eq!(stage.shell.pointer.edge, None, "the thumb, not the edge");
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Default);

    // Dragged from the thumb to the bottom of the panel, the list shows
    // its oldest merge, and nothing is opened or selected.
    let bottom = (0..stage.shell.rows)
        .rev()
        .find(|&row| {
            let cells = stage.shell.shown_row(row);
            let symbol = cells.get(usize::from(column)).map(|cell| cell.symbol());
            matches!(symbol, Some("│" | "┃"))
        })
        .expect("the border runs down the panel");
    let to = cell_point(&stage, column, bottom);
    let from = Point::new(on_thumb.x, on_thumb.y - bar);
    stage.drag(from, Point::new(to.x, to.y - bar));
    let text = stage.shell.text();
    assert!(text.contains("entry-19"), "the oldest merge:\n{text}");
    assert!(!text.contains("entry-00"), "the newest scrolled off");
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.selection().is_none(), "nothing is selected");
    assert!(tui.detail_view().is_none(), "nothing opened over the chat");
    assert!(stage.shell.take_effects().is_empty(), "no resize, no copy");
    let (_, after) = thumb(&stage);
    assert!(
        after.first() > Some(&top),
        "the thumb moved down: {after:?}"
    );
}
