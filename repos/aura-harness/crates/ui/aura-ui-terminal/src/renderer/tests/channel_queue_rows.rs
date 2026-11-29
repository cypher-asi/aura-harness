//! QUEUE's entries as one item each: the pointer and the highlight fill
//! an entry's four rows and nothing else, the keys move by entry, the
//! wheel scrolls without moving the highlight, and Enter shows the
//! entry's full detail until Esc or `← QUEUE` goes back.

use super::channel_queue::{
    focus_side, press, queue_app, queue_buffer, resting_queue_app, send_queue, zode_queue, TALL,
};
use super::*;
use crate::events::MergeEntryView;
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// The rows from `from` to `to` of `buffer` whose cell at column `x` has
/// the background `bg`.
fn rows_lit(buffer: &Buffer, x: u16, (from, to): (u16, u16), bg: Color) -> Vec<u16> {
    (from..to).filter(|&y| buffer[(x, y)].bg == bg).collect()
}

/// The column the side panel's rows start at, and the first row of the
/// entry titled `title`.
fn entry_at(buffer: &Buffer, title: &str) -> (u16, u16) {
    let y = row_of(buffer, title);
    (super::channel_queue::dot_x(buffer, y, title) - 1, y)
}

#[test]
fn test_the_pointer_fills_the_four_rows_of_the_entry_under_it() {
    let mut app = resting_queue_app();
    send_queue(&mut app, zode_queue());
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let (x, top) = entry_at(&buffer, "escapes");
    // On its third row, off any link.
    mouse_at(&mut app, MouseEventKind::Moved, (x + 20, top + 2));
    let lit = queue_buffer(&mut app, &theme);
    let hover = theme.colors.surface_hover;
    for column in [x, x + 3, x + 20] {
        assert_eq!(
            rows_lit(&lit, column, (top - 6, top + 10), hover),
            [top, top + 1, top + 2, top + 3],
            "column {column}"
        );
    }
}

#[test]
fn test_the_highlight_fills_four_rows_and_down_moves_it_one_entry() {
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    focus_side(&mut app);
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let selection = theme.colors.selection;
    let (x, first) = entry_at(&buffer, "lexer");
    let rows = |buffer: &Buffer| rows_lit(buffer, x + 1, (first - 2, first + 12), selection);
    assert_eq!(rows(&buffer), [first, first + 1, first + 2, first + 3]);
    assert_eq!(app.selected_channel_queue_entry(), 0);

    press(&mut app, KeyCode::Down);
    let buffer = queue_buffer(&mut app, &theme);
    assert_eq!(app.selected_channel_queue_entry(), 1);
    let next = first + 4;
    assert_eq!(rows(&buffer), [next, next + 1, next + 2, next + 3]);
    press(&mut app, KeyCode::End);
    queue_buffer(&mut app, &theme);
    assert_eq!(app.selected_channel_queue_entry(), 2);
    press(&mut app, KeyCode::Home);
    assert_eq!(app.selected_channel_queue_entry(), 0);
}

#[test]
fn test_the_wheel_scrolls_entries_and_leaves_the_highlight() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.entries = (0..12)
        .map(|n| MergeEntryView {
            id: format!("q{n}"),
            branch: format!("aura/entry-{n:02}"),
            ..queue.entries[0].clone()
        })
        .collect();
    send_queue(&mut app, queue);
    focus_side(&mut app);
    let rows = render_rows_sized(&mut app, 140, 30);
    let top = line_with(&rows, "entry-00");
    let column = u16::try_from(char_column(&rows[top], "entry-00")).unwrap();
    let at = (column, u16::try_from(top).unwrap());
    mouse_at(&mut app, MouseEventKind::ScrollDown, at);
    mouse_at(&mut app, MouseEventKind::ScrollDown, at);
    let rows = render_rows_sized(&mut app, 140, 30);
    assert!(
        rows[top].contains("entry-02"),
        "two entries a notch each: {}",
        rows[top]
    );
    assert!(!rows.iter().any(|row| row.contains("entry-00")));
    assert_eq!(app.selected_channel_queue_entry(), 0, "the highlight stays");
    press(&mut app, KeyCode::Down);
    let rows = render_rows_sized(&mut app, 140, 30);
    assert_eq!(app.selected_channel_queue_entry(), 1);
    assert!(
        rows.iter().any(|row| row.contains("entry-01")),
        "back to it"
    );
}

/// `#zode`'s queue with a failure of tests and a broken target, on
/// QUEUE with the failed entry highlighted.
fn failed_detail_app() -> crate::App {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.broken = Some("main at 1234abcd fails cli_golden_top_level_help on its own".into());
    queue.entries[1] = MergeEntryView {
        failing_tests: vec!["cli_golden_top_level_help".to_string()],
        failure_excerpt: Some(
            "---- cli_golden_top_level_help stdout ----\n+  changelog".to_string(),
        ),
        pr: Some("https://github.com/o/r/pull/12".to_string()),
        ..queue.entries[1].clone()
    };
    send_queue(&mut app, queue);
    focus_side(&mut app);
    press(&mut app, KeyCode::Down);
    app
}

#[test]
fn test_enter_shows_the_failing_tests_and_their_output_and_esc_comes_back() {
    let mut app = failed_detail_app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(rows[line_with(&rows, "escapes") + 3].contains("cli_golden_top_level_help"));
    press(&mut app, KeyCode::Enter);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let back = line_with(&rows, "← QUEUE");
    let broken = line_with(&rows, "main is broken");
    let failed = line_with(&rows, "FAILED");
    let failing = line_with(&rows, "Failing");
    let diff = line_with(&rows, "+  changelog");
    let agent = line_with(&rows, "Agent");
    assert!(back < broken && broken < failed, "the broken target first");
    assert!(
        failed < failing && failing < diff && diff < agent,
        "the failure first"
    );
    assert!(rows[failing].contains("cli_golden"), "{}", rows[failing]);
    assert!(rows[line_with(&rows, "Attempts")].contains('2'));
    assert!(rows[line_with(&rows, "PR ")].contains("#12"));
    assert!(
        rows.iter().any(|row| row.contains("Queue again")),
        "its action"
    );
    assert!(
        !rows.iter().any(|row| row.contains("lexer")),
        "that entry alone"
    );

    press(&mut app, KeyCode::Esc);
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(!rows.iter().any(|row| row.contains("← QUEUE")));
    assert!(
        rows.iter().any(|row| row.contains("lexer")),
        "the list again"
    );
    assert_eq!(
        app.selected_channel_queue_entry(),
        1,
        "on the entry it showed"
    );
}

#[test]
fn test_a_click_on_an_entry_opens_its_detail_and_one_on_back_closes_it() {
    let mut app = failed_detail_app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "readme");
    let x = u16::try_from(char_column(&rows[top + 2], "landed")).unwrap();
    let click = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, click, (x, u16::try_from(top + 2).unwrap()));
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(rows.iter().any(|row| row.contains("MERGED")), "its detail");
    assert!(app.opened_links().is_empty());
    let back = line_with(&rows, "← QUEUE");
    let x = u16::try_from(char_column(&rows[back], "← QUEUE")).unwrap();
    mouse_at(&mut app, click, (x + 2, u16::try_from(back).unwrap()));
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(!rows.iter().any(|row| row.contains("← QUEUE")));
    assert_eq!(app.selected_channel_queue_entry(), 2);
}

#[test]
fn test_the_detail_shows_every_time_and_the_pointer_shows_one_in_full() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    let queued = chrono::Local::now() - chrono::Duration::seconds(90);
    queue.entries[0].queued_at = queued.to_rfc3339();
    queue.entries[0].started_at = Some(chrono::Local::now().to_rfc3339());
    send_queue(&mut app, queue);
    focus_side(&mut app);
    press(&mut app, KeyCode::Enter);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let time = line_with(&rows, "1 minute ago");
    assert!(rows[time].contains("Queued"), "{}", rows[time]);
    assert!(rows[line_with(&rows, "Started")].contains("just now"));
    let x = u16::try_from(char_column(&rows[time], "1 minute ago")).unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Moved,
        (x, u16::try_from(time).unwrap()),
    );
    let rows = render_rows_sized(&mut app, 140, TALL);
    let exact = crate::components::exact_time(&queued);
    assert!(
        rows[time].contains(&exact[..10]),
        "the full time, {exact}: {}",
        rows[time]
    );
}
