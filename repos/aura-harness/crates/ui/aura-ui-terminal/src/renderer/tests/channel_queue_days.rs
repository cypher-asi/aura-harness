//! QUEUE's merges under the day each was queued on, newest queued first:
//! a foldable heading over each day's, one row beside the four of a
//! merge, so a click lands on the right row whatever is above it, and no
//! blank row under a heading or after a day's last merge.

use super::channel_queue::{entry, queue_app, queue_buffer, send_queue, zode_queue};
use super::*;
use crate::app::HoverTarget;
use crate::events::{MergeQueueView, MergeStateView};
use crate::wall_clock::local_rfc3339;
use crossterm::event::{MouseButton, MouseEventKind};

/// `#zode`'s queue with its oldest merge queued the day before the rest.
fn two_day_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[2] = crate::events::MergeEntryView {
        queued_at: local_rfc3339(2024, 11, 26, (12, 0, 0)),
        ..entry("q1", "docs/readme", MergeStateView::Merged)
    };
    for newer in &mut queue.entries[..2] {
        newer.queued_at = local_rfc3339(2024, 11, 27, (12, 0, 0));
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
fn test_a_merge_queued_one_day_and_landed_the_next_stays_under_its_queue_day() {
    let mut app = queue_app();
    let mut queue = two_day_queue();
    // The oldest landed the next day, after the others changed.
    queue.entries[2].changed_at = Some(local_rfc3339(2024, 11, 28, (12, 0, 0)));
    queue.entries[2].finished_at = Some(local_rfc3339(2024, 11, 28, (12, 0, 0)));
    send_queue(&mut app, queue);
    let buffer = queue_buffer(&mut app, &test_theme());
    let newer = row_of(&buffer, "▾  WEDNESDAY, NOVEMBER 27 2024");
    let lexer = row_of(&buffer, "lexer");
    let older = row_of(&buffer, "▾  TUESDAY, NOVEMBER 26 2024");
    let readme = row_of(&buffer, "readme");
    assert_eq!(lexer, newer + 1, "the newest queued still on top");
    assert_eq!(readme, older + 1, "under the day it was queued");
    assert!(older > lexer);
    let text: String = (0..buffer.area.height)
        .map(|y| super::channel_queue::row_text(&buffer, y))
        .collect();
    assert!(!text.contains("NOVEMBER 28"), "no heading for the landing");
}

#[test]
fn test_a_queue_sent_by_last_change_is_listed_newest_queued_first() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    // An older hub's order: the one that changed last first.
    queue.entries.reverse();
    send_queue(&mut app, queue);
    let buffer = queue_buffer(&mut app, &test_theme());
    let (lexer, escapes, readme) = (
        row_of(&buffer, "lexer"),
        row_of(&buffer, "escapes"),
        row_of(&buffer, "readme"),
    );
    assert!(lexer < escapes && escapes < readme, "q3, q2, q1");
}

#[test]
fn test_the_order_stays_put_as_a_split_batch_runs_and_lands() {
    let mut app = queue_app();
    let order = |app: &mut crate::App| -> Vec<u16> {
        let buffer = queue_buffer(app, &test_theme());
        ["lexer", "escapes", "readme"]
            .map(|title| row_of(&buffer, title))
            .to_vec()
    };
    let mut queue = zode_queue();
    for entry in &mut queue.entries {
        entry.state = MergeStateView::Queued;
        entry.finished_at = None;
    }
    send_queue(&mut app, queue.clone());
    let before = order(&mut app);
    // q1 and q2 split out of a failed batch and run again; q1 lands.
    queue.entries[2].state = MergeStateView::Merged;
    queue.entries[2].changed_at = Some(local_rfc3339(2024, 11, 28, (9, 0, 0)));
    queue.entries[1].state = MergeStateView::Running;
    queue.entries[1].started_at = Some(local_rfc3339(2024, 11, 28, (9, 30, 0)));
    queue.entries[1].changed_at = Some(local_rfc3339(2024, 11, 28, (9, 30, 0)));
    queue.entries.reverse();
    send_queue(&mut app, queue);
    assert_eq!(order(&mut app), before);
}

#[test]
fn test_a_click_under_a_later_heading_opens_that_merge_and_one_on_it_folds_the_day() {
    let mut app = queue_app();
    let mut queue = two_day_queue();
    // Keep the queued days fixed for folding, but give the running row
    // the same elapsed time on every render of this golden.
    queue.entries[0].started_at =
        Some((chrono::Utc::now() - chrono::Duration::days(738)).to_rfc3339());
    send_queue(&mut app, queue);
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let readme = row_of(&buffer, "readme");
    let (x, _) = find_cell(&buffer, readme, "readme").unwrap();
    let click = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, click, (x, readme + 2));
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x, readme + 2),
    );
    assert_eq!(
        app.merge_entry_panel().map(|panel| panel.entry_id.as_str()),
        Some("q1"),
        "the merge under the second heading"
    );
    app.close_detail();

    let buffer = queue_buffer(&mut app, &theme);
    let older = row_of(&buffer, "TUESDAY");
    let (x, _) = find_cell(&buffer, older, "TUESDAY").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (x, older));
    assert!(matches!(app.hover(), Some(HoverTarget::ChannelQueueDay(_))));
    mouse_at(&mut app, click, (x, older));
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x, older));
    assert!(
        app.merge_entry_panel().is_none(),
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
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x, older));
    row_of(&queue_buffer(&mut app, &theme), "readme");
}
