//! QUEUE's entries as one item each: the pointer fills an entry's four
//! rows and nothing else, nothing is lit at rest, the wheel scrolls
//! without moving the highlight, and a click opens the entry in full
//! over the chat, the list staying beside it, until its close button.

use super::channel_queue::{open_entry, queue_app, queue_buffer, send_queue, zode_queue, TALL};
use super::*;
use crate::events::MergeEntryView;
use crossterm::event::{MouseButton, MouseEventKind};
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
    let mut app = queue_app();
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
fn test_no_entry_is_lit_at_rest_and_the_arrows_leave_the_highlight() {
    use crossterm::event::KeyCode;
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    let theme = test_theme();
    super::channel_queue::press(&mut app, KeyCode::Down);
    let buffer = queue_buffer(&mut app, &theme);
    assert_eq!(app.selected_channel_queue_entry(), 0);
    let (x, first) = entry_at(&buffer, "lexer");
    for bg in [theme.colors.selection, theme.colors.surface_hover] {
        let lit = rows_lit(&buffer, x + 1, (first - 2, first + 12), bg);
        assert!(lit.is_empty(), "{bg:?}: {lit:?}");
    }
}

#[test]
fn test_the_wheel_scrolls_entries_and_leaves_the_highlight() {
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
    let rows = render_rows_sized(&mut app, 140, 30);
    let top = line_with(&rows, "entry-00");
    let column = u16::try_from(char_column(&rows[top], "entry-00")).unwrap();
    let at = (column, u16::try_from(top).unwrap());
    // A notch a row: the day's heading, one row over the first entry,
    // then an entry each.
    for _ in 0..3 {
        mouse_at(&mut app, MouseEventKind::ScrollDown, at);
    }
    let rows = render_rows_sized(&mut app, 140, 30);
    let list_top = top - 1;
    assert!(
        rows[list_top].contains("entry-02"),
        "the heading, then two entries: {}",
        rows[list_top]
    );
    assert!(!rows.iter().any(|row| row.contains("entry-00")));
    assert_eq!(app.selected_channel_queue_entry(), 0, "the highlight stays");
}

/// `#zode`'s queue with a failure of tests and a broken target, on
/// QUEUE.
fn failed_detail_app() -> crate::App {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.broken = Some("main at 1234abcd fails cli_golden_top_level_help on its own".into());
    queue.entries[1] = MergeEntryView {
        failing_tests: vec!["cli_golden_top_level_help".to_string()],
        failure_excerpt: Some(
            "---- cli_golden_top_level_help stdout ----\n+  changelog".to_string(),
        ),
        pr_node: Some("PR12".into()),
        pr: Some("https://github.com/o/r/pull/12".to_string()),
        ..queue.entries[1].clone()
    };
    send_queue(&mut app, queue);
    app
}

#[test]
fn test_the_detail_shows_the_failing_tests_and_their_output_first() {
    let mut app = failed_detail_app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(rows[line_with(&rows, "escapes") + 3].contains("cli_golden_top_level_help"));
    open_entry(&mut app, "escapes");
    let rows = render_rows_sized(&mut app, 140, TALL);
    let header = line_with(&rows, "MERGE Q2 ESCAPES");
    assert!(rows[header].contains("FAILED"), "{}", rows[header]);
    let broken = line_with(&rows, "main is broken");
    let failed = line_with(&rows, "FAILED  q2abc1");
    let failing = line_with(&rows, "Failing");
    let diff = line_with(&rows, "+  changelog");
    let agent = line_with(&rows, "Agent");
    assert!(
        header < broken && broken < failed,
        "the broken target first"
    );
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
}

#[test]
fn test_a_click_on_an_entry_opens_it_over_the_chat_until_its_close_button() {
    let mut app = failed_detail_app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "readme");
    let x = u16::try_from(char_column(&rows[top + 2], "landed")).unwrap();
    let click = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, click, (x, u16::try_from(top + 2).unwrap()));
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x, u16::try_from(top + 2).unwrap()),
    );
    let opened = app.merge_entry_panel().map(|panel| panel.entry_id.clone());
    assert_eq!(opened.as_deref(), Some("q1"));
    assert_eq!(app.selected_channel_queue_entry(), 2);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let header = line_with(&rows, "MERGE Q1 README");
    assert!(
        rows.iter().any(|row| row.contains("MERGED  q1abc1")),
        "its detail"
    );
    assert!(rows[line_with(&rows, "docs/readme")].contains("readme"));
    assert!(app.opened_links().is_empty());
    let list = line_with(&rows, "fix/escapes");
    assert!(
        char_column(&rows[list], "fix/escapes") > char_column(&rows[header], "MERGE"),
        "the list stays beside it"
    );
    let x = u16::try_from(char_column(&rows[header], "✕")).unwrap();
    mouse_at(&mut app, click, (x, u16::try_from(header).unwrap()));
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x, u16::try_from(header).unwrap()),
    );
    assert!(app.merge_entry_panel().is_none());
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(!rows.iter().any(|row| row.contains("MERGE Q1")));
}

#[test]
fn test_the_detail_shows_every_time_and_the_pointer_shows_one_in_full() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    let queued = chrono::Local::now() - chrono::Duration::seconds(90);
    queue.entries[0].queued_at = queued.to_rfc3339();
    queue.entries[0].started_at = Some(chrono::Local::now().to_rfc3339());
    send_queue(&mut app, queue);
    open_entry(&mut app, "lexer");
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

#[test]
fn test_an_entry_s_dot_is_centred_under_the_chevrons_where_the_front_end_draws_icons() {
    let dot = |app: &mut crate::App| {
        let buffer = queue_buffer(app, &test_theme());
        let y = row_of(&buffer, "escapes");
        let x = super::channel_queue::dot_x(&buffer, y, "escapes");
        let centred = app
            .content_runs()
            .iter()
            .any(|run| run.kind == crate::RunKind::CentredIcon && run.contains(x, y));
        (buffer[(x, y)].clone(), centred)
    };
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    let (plain, centred) = dot(&mut app);
    assert_eq!(plain.symbol(), "●");
    assert!(!centred, "a terminal");
    app.set_host_icons(true);
    let (hosted, centred) = dot(&mut app);
    assert_eq!(hosted.symbol(), "●");
    assert!(centred, "the desktop centres it");
}
