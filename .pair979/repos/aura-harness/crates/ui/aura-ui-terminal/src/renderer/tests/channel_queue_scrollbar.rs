//! QUEUE's scrollbar drags like the chat's: a press on its thumb, or on
//! the blank column beside it, takes hold of it rather than the entry
//! card under it, and dragging it scrolls the list without selecting
//! text, opening an entry or moving the highlight.

use super::channel_queue::{queue_app, send_queue, zode_queue};
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::events::MergeEntryView;
use crossterm::event::{MouseButton, MouseEventKind};

const QUEUE: PaneTab = PaneTab::Side(SidePanelTab::ChannelQueue);

/// `#zode` on QUEUE with twelve merges, more than fit, drawn.
fn long_queue() -> crate::App {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.entries = (0..12)
        .map(|n| MergeEntryView {
            // Queued at the same time: the higher id, the newer.
            id: format!("q{}", 12 - n),
            branch: format!("aura/entry-{n:02}"),
            ..queue.entries[0].clone()
        })
        .collect();
    send_queue(&mut app, queue);
    render_rows_sized(&mut app, 140, 30);
    app
}

#[test]
fn test_dragging_the_queue_scrollbar_scrolls_the_list_and_opens_nothing() {
    let mut app = long_queue();
    let bar = app.panel_scrollbar(QUEUE).expect("QUEUE overflows");
    assert_eq!(bar.first, 0, "at the top");
    let panel = app.areas.sandbox.expect("the side panel is drawn");
    assert_eq!(bar.track.x, panel.right() - 1, "on the right border");

    // The thumb sits at the top; take it there and drag it to the bottom.
    let (column, top, bottom) = (bar.track.x, bar.track.y, bar.track.bottom() - 1);
    let left = MouseButton::Left;
    mouse_at(&mut app, MouseEventKind::Down(left), (column, top));
    assert!(app.scrollbar_held(), "the scrollbar took the press");
    assert!(app.selection().is_none(), "no text selection starts");
    assert!(app.merge_entry_panel().is_none(), "no entry opened");
    let drag = crossterm::event::MouseEvent {
        kind: MouseEventKind::Drag(left),
        column,
        row: bottom,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    let moved = app.handle_mouse(drag);
    assert!(moved, "the list scrolled, so there is a frame to draw");
    mouse_at(&mut app, MouseEventKind::Up(left), (column, bottom));
    assert!(!app.scrollbar_held());

    let rows = render_rows_sized(&mut app, 140, 30);
    let shown = rows.join("\n");
    assert!(shown.contains("entry-11"), "the oldest merge: {shown}");
    assert!(!shown.contains("entry-00"), "the newest scrolled off");
    let bar = app.panel_scrollbar(QUEUE).expect("still overflows");
    assert_eq!(bar.first, bar.last, "the thumb is at the bottom");
    assert!(app.selection().is_none());
    assert!(app.merge_entry_panel().is_none(), "no entry opened");
    assert_eq!(app.selected_channel_queue_entry(), 0, "the highlight stays");

    // The blank column beside the track takes hold of it too, and a
    // press there above the thumb jumps it to the top.
    let beside = column - 1;
    mouse_at(&mut app, MouseEventKind::Down(left), (beside, top));
    assert!(app.scrollbar_held());
    mouse_at(&mut app, MouseEventKind::Up(left), (beside, top));
    let rows = render_rows_sized(&mut app, 140, 30);
    assert!(rows.join("\n").contains("entry-00"), "back at the top");
    assert!(app.merge_entry_panel().is_none());
}
