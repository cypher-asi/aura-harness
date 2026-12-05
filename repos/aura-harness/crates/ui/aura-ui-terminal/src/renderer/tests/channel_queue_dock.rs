//! QUEUE's docked sections and full-bleed list: `Merges into main` is the
//! panel's last row under a rule, IN FLIGHT right above it, and the list
//! runs from the body's first row to the rule over them, its last line on
//! the row above that rule once it is scrolled to the end, where the
//! pointer still finds the merge under it.

use super::channel_queue::{entry, queue_app, send_queue, zode_queue, TALL};
use super::*;
use crate::events::{MergeLiveView, MergeQueueView, MergeStateView};
use crossterm::event::{MouseButton, MouseEventKind};

/// `#zode`'s queue eighteen merges long, the oldest `aura/last-merge`,
/// with `older` merges not sent yet.
fn long_queue(older: u64) -> MergeQueueView {
    let mut queue = zode_queue();
    for _ in 0..5 {
        queue.entries.extend(zode_queue().entries);
    }
    queue
        .entries
        .push(entry("q9", "aura/last-merge", MergeStateView::Merged));
    // All queued at once, so the ids say the order: the first the newest.
    let count = queue.entries.len();
    for (at, entry) in queue.entries.iter_mut().enumerate() {
        entry.id = format!("q{}", count - at);
    }
    queue.older = older;
    queue
}

/// The screen of `app` 30 rows tall after the wheel scrolled QUEUE all
/// the way down.
fn scrolled_to_the_end(app: &mut crate::App) -> Vec<String> {
    let rows = render_rows_sized(app, 140, 30);
    let top = line_with(&rows, "lexer");
    let column = u16::try_from(char_column(&rows[top], "lexer")).unwrap();
    let at = (column, u16::try_from(top).unwrap());
    for _ in 0..100 {
        mouse_at(app, MouseEventKind::ScrollDown, at);
    }
    render_rows_sized(app, 140, 30)
}

#[test]
fn test_the_target_is_docked_last_under_in_flight() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.live = vec![MergeLiveView {
        id: "q3".to_string(),
        running: true,
        ..MergeLiveView::default()
    }];
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let flight = line_with(&rows, "IN FLIGHT");
    let target = line_with(&rows, "Merges into main");
    assert!(flight < target, "IN FLIGHT over the target");
    let x = char_column(&rows[target], "Merges into");
    let at = |y: usize| rows[y].chars().nth(x).unwrap_or(' ');
    assert_eq!(at(flight - 1), '─', "a rule over IN FLIGHT");
    assert_eq!(at(target - 1), '─', "a rule over the target");
    assert_eq!(at(target + 1), '─', "the bottom border under it");
    assert!(
        rows[flight..target - 1]
            .iter()
            .any(|row| row.contains("lexer")),
        "the running merge in IN FLIGHT"
    );
}

#[test]
fn test_scrolled_to_the_end_the_last_line_sits_on_the_rule() {
    let mut app = queue_app();
    send_queue(&mut app, long_queue(0));
    let rows = scrolled_to_the_end(&mut app);
    let target = line_with(&rows, "Merges into main");
    let last = line_with(&rows, "last-merge");
    assert_eq!(last + 3, target - 2, "no blank row over the rule");
}

#[test]
fn test_with_older_merges_their_count_is_the_last_line() {
    let mut app = queue_app();
    send_queue(&mut app, long_queue(40));
    let rows = scrolled_to_the_end(&mut app);
    let target = line_with(&rows, "Merges into main");
    let last = line_with(&rows, "last-merge");
    let note = line_with(&rows, "40 older merges");
    assert_eq!((last + 5, note), (note, target - 2), "{rows:#?}");
}

#[test]
fn test_the_pointer_finds_the_merge_under_it_scrolled_to_the_end() {
    let mut app = queue_app();
    send_queue(&mut app, long_queue(0));
    let rows = scrolled_to_the_end(&mut app);
    let last = line_with(&rows, "last-merge");
    let x = u16::try_from(char_column(&rows[last], "last-merge")).unwrap();
    let y = u16::try_from(last + 2).unwrap();
    let index = app.open_channel_queue().unwrap().entries.len() - 1;
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert_eq!(
        app.hover(),
        Some(crate::app::HoverTarget::ChannelQueueRow(index))
    );
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    assert_eq!(app.selected_channel_queue_entry(), index);
}
