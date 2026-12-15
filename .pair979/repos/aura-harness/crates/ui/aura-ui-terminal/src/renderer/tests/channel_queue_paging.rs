//! QUEUE's pages: the session sends the newest merges a page at a time,
//! `N older merges` under the list counts the rest, and the last entry
//! coming on screen asks for the next page, once per page.

use super::channel_queue::{queue_app_with_events, send_queue, sent, zode_queue};
use super::*;
use crate::events::{MergeQueueView, UiEvent};

/// `#zode`'s queue with `older` merges not sent yet.
fn paged_queue(older: u64) -> MergeQueueView {
    MergeQueueView {
        older,
        ..zode_queue()
    }
}

#[test]
fn test_older_merges_are_counted_under_the_list_and_asked_for_once() {
    let (mut app, mut rx) = queue_app_with_events();
    send_queue(&mut app, paged_queue(150));
    let rows = render_rows_sized(&mut app, 140, 60);
    let note = line_with(&rows, "150 older merges");
    assert_eq!(note, line_with(&rows, "readme") + 5, "under the last entry");
    render_rows_sized(&mut app, 140, 60);
    let asked = sent(&mut rx);
    assert_eq!(asked.len(), 1, "once per page shown: {asked:?}");
    assert!(
        matches!(&asked[0], UiEvent::LoadOlderMerges { channel_id } if channel_id == "c1"),
        "{asked:?}"
    );

    // The next page came: one more ask once its last entry shows.
    let mut more = paged_queue(50);
    more.entries.extend(zode_queue().entries);
    send_queue(&mut app, more);
    render_rows_sized(&mut app, 140, 80);
    assert_eq!(sent(&mut rx).len(), 1);
}

#[test]
fn test_a_whole_history_asks_for_nothing() {
    let (mut app, mut rx) = queue_app_with_events();
    send_queue(&mut app, paged_queue(0));
    let screen = render_rows_sized(&mut app, 140, 60).join("\n");
    assert!(!screen.contains("older merge"), "{screen}");
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_older_merges_are_asked_for_once_the_last_entry_is_on_screen() {
    use crossterm::event::MouseEventKind;
    let (mut app, mut rx) = queue_app_with_events();
    let mut long = paged_queue(10);
    for _ in 0..6 {
        long.entries.extend(zode_queue().entries);
    }
    let entries = long.entries.len();
    send_queue(&mut app, long);
    let rows = render_rows_sized(&mut app, 140, 30);
    assert!(
        sent(&mut rx).is_empty(),
        "the last entry is not on screen yet"
    );
    let top = line_with(&rows, "lexer");
    let column = u16::try_from(char_column(&rows[top], "lexer")).unwrap();
    let at = (column, u16::try_from(top).unwrap());
    for _ in 0..entries {
        mouse_at(&mut app, MouseEventKind::ScrollDown, at);
    }
    render_rows_sized(&mut app, 140, 30);
    let asked = sent(&mut rx);
    assert!(
        asked
            .iter()
            .any(|event| matches!(event, UiEvent::LoadOlderMerges { .. })),
        "{asked:?}"
    );
}
