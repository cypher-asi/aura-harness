//! QUEUE's merges under the day each last changed on (else was queued
//! on): a foldable heading over each day's, one row beside the four of a
//! merge, so a click lands on the right row whatever is above it, and no
//! blank row under a heading or after a day's last merge.

use super::channel_queue::{entry, queue_app, queue_buffer, send_queue, zode_queue};
use super::*;
use crate::app::HoverTarget;
use crate::events::{MergeQueueView, MergeStateView};
use crossterm::event::{MouseButton, MouseEventKind};

/// `#zode`'s queue with its oldest merge queued the day before the rest.
fn two_day_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[2] = crate::events::MergeEntryView {
        queued_at: "2024-11-26T12:00:00Z".to_string(),
        ..entry("q1", "docs/readme", MergeStateView::Merged)
    };
    for newer in &mut queue.entries[..2] {
        newer.queued_at = "2024-11-27T12:00:00Z".to_string();
    }
    queue
}

#[test]
fn test_merges_are_listed_under_the_day_each_was_queued() {
    let mut app = queue_app();
    send_queue(&mut app, two_day_queue());
    let buffer = queue_buffer(&mut app, &test_theme());
    let newer = row_of(&buffer, "▾  WEDNESDAY, NOVEMBER 27 2024");
    let lexer = row_of(&buffer, "lexer");
    let escapes = row_of(&buffer, "escapes");
    let older = row_of(&buffer, "▾  TUESDAY, NOVEMBER 26 2024");
    let readme = row_of(&buffer, "readme");
    assert_eq!(lexer, newer + 1, "the first merge right under its heading");
    assert_eq!(escapes, lexer + 4);
    assert_eq!(older, escapes + 4, "no blank row above a later heading");
    assert_eq!(readme, older + 1);
}

#[test]
fn test_a_merge_queued_one_day_and_landed_the_next_is_under_the_later_day() {
    let mut app = queue_app();
    let mut queue = two_day_queue();
    for entry in &mut queue.entries {
        entry.queued_at = "2024-11-26T12:00:00Z".to_string();
    }
    queue.entries[0].changed_at = Some("2024-11-27T12:00:00Z".to_string());
    send_queue(&mut app, queue);
    let buffer = queue_buffer(&mut app, &test_theme());
    let landed = row_of(&buffer, "▾  WEDNESDAY, NOVEMBER 27 2024");
    let lexer = row_of(&buffer, "lexer");
    let queued = row_of(&buffer, "▾  TUESDAY, NOVEMBER 26 2024");
    assert_eq!(lexer, landed + 1, "under the day it last changed");
    assert!(queued > lexer, "the others under the day they were queued");
}

#[test]
fn test_a_click_under_a_later_heading_opens_that_merge_and_one_on_it_folds_the_day() {
    let mut app = queue_app();
    send_queue(&mut app, two_day_queue());
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let readme = row_of(&buffer, "readme");
    let (x, _) = find_cell(&buffer, readme, "readme").unwrap();
    let click = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, click, (x, readme + 2));
    assert_eq!(
        app.channel_queue_detail().map(|entry| entry.id.as_str()),
        Some("q1"),
        "the merge under the second heading"
    );
    let detail = queue_buffer(&mut app, &theme);
    let back = row_of(&detail, "← QUEUE");
    let (x, _) = find_cell(&detail, back, "← QUEUE").unwrap();
    mouse_at(&mut app, click, (x + 1, back));
    assert!(app.channel_queue_detail().is_none(), "back to the list");

    let buffer = queue_buffer(&mut app, &theme);
    let older = row_of(&buffer, "TUESDAY");
    let (x, _) = find_cell(&buffer, older, "TUESDAY").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (x, older));
    assert!(matches!(app.hover(), Some(HoverTarget::ChannelQueueDay(_))));
    mouse_at(&mut app, click, (x, older));
    assert!(
        app.channel_queue_detail().is_none(),
        "a heading opens no merge"
    );
    let folded = queue_buffer(&mut app, &theme);
    row_of(&folded, "▸  TUESDAY");
    let screen: String = (0..folded.area.height)
        .flat_map(|y| (0..folded.area.width).map(move |x| (x, y)))
        .map(|at| folded[at].symbol().to_string())
        .collect();
    assert!(!screen.contains("readme"), "its merge is folded away");
    assert!(screen.contains("escapes"), "the other day stays open");
    mouse_at(&mut app, click, (x, older));
    row_of(&queue_buffer(&mut app, &theme), "readme");
}
