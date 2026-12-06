mod folds;
mod hover;
mod icon_column;
mod pitch;
mod send_now;
mod show_less;

use crate::events::{QueuedItemView, UiCommand};
use crate::{App, Theme};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

pub(super) fn queue_of(texts: &[&str]) -> UiCommand {
    UiCommand::SetQueue(
        texts
            .iter()
            .zip(1..)
            .map(|(text, id)| QueuedItemView {
                id,
                text: (*text).to_string(),
                editable: !text.starts_with('/'),
                urgent: false,
            })
            .collect(),
    )
}

/// The text of each row of a 160 by 30 screen, `app` drawn on it.
pub(super) fn rows(app: &mut App) -> Vec<String> {
    rows_in(app, 30)
}

/// The text of each row of a screen 160 wide and `height` tall, `app`
/// drawn on it.
pub(super) fn rows_in(app: &mut App, height: u16) -> Vec<String> {
    // On a held clock: frames compared whole show the same FILES tab
    // wait, however long the machine takes between them.
    app.hold_frame_time();
    let backend = ratatui::backend::TestBackend::new(160, height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

pub(super) fn row_with<'a>(rows: &'a [String], needle: &str) -> Option<(usize, &'a String)> {
    rows.iter()
        .enumerate()
        .find(|(_, row)| row.contains(needle))
}

#[test]
fn the_panel_shows_the_count_and_the_entries_above_the_input() {
    let mut app = App::new();
    app.process_command(queue_of(&["first message", "second message", "/compact"]));
    let rows = rows(&mut app);

    let (header, header_row) = row_with(&rows, "3 queued").expect("header");
    assert!(
        header_row.contains('▾') && header_row.contains("3 queued · 1 command"),
        "{header_row:?}"
    );
    assert!(header_row.contains(" —  │"), "{header_row:?}");
    let (first, _) = row_with(&rows, "first message").expect("first entry");
    let (second, _) = row_with(&rows, "second message").expect("second entry");
    let (third, _) = row_with(&rows, "/compact").expect("third entry");
    assert_eq!(
        [first, second, third],
        [header + 1, header + 3, header + 5],
        "two rows each"
    );
    assert!(
        rows[first + 1].contains("your message"),
        "{:?}",
        rows[first + 1]
    );
    assert!(rows[third + 1].contains("work"), "{:?}", rows[third + 1]);
    // The last: the projects list's "+ New project" is drawn so too.
    let prompt = rows
        .iter()
        .rposition(|row| row.contains("│ +  "))
        .expect("the input");
    assert!(prompt > third, "the panel sits above the input");
    assert!(rows[header - 1].contains('├'), "{:?}", rows[header - 1]);
    assert!(
        !rows.iter().any(|row| row.contains("Send Now")),
        "actions wait for the pointer"
    );
}

#[test]
fn no_panel_without_queued_work() {
    let mut app = App::new();
    assert!(row_with(&rows(&mut app), "queued").is_none());
    app.process_command(queue_of(&["one"]));
    assert!(row_with(&rows(&mut app), "1 queued").is_some());
    app.process_command(queue_of(&[]));
    assert!(row_with(&rows(&mut app), "queued").is_none());
}

#[test]
fn a_folded_panel_shows_only_its_header() {
    let mut app = App::new();
    app.process_command(queue_of(&["first message"]));
    app.toggle_queue_collapsed();
    let rows = rows(&mut app);

    let (_, header) = row_with(&rows, "1 queued").expect("header");
    assert!(header.contains(" +  │"), "{header:?}");
    assert!(row_with(&rows, "first message").is_none());
}

#[test]
fn long_queues_show_five_rows_and_count_the_rest() {
    let mut app = App::new();
    app.process_command(queue_of(&["m1", "m2", "m3", "m4", "m5", "m6", "m7"]));
    let rows = rows(&mut app);

    let (header, header_row) = row_with(&rows, "7 queued").expect("header");
    assert!(row_with(&rows, "m5 ").is_some());
    assert!(row_with(&rows, "m6 ").is_none());
    assert!(
        header_row.contains("+2 more   —"),
        "right-aligned in the header: {header_row:?}"
    );
    let (more, _) = row_with(&rows, "+2 more").unwrap();
    assert_eq!(more, header);
}

#[test]
fn the_hovered_row_shows_its_actions_and_long_text_is_cut() {
    let mut app = App::new();
    let long = "word ".repeat(40);
    app.process_command(queue_of(&[&long, "/compact"]));
    let _ = rows(&mut app);
    let area = app.queue_areas().rows[0].row;
    let row = usize::from(area.y);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: area.x + 2,
        row: area.y,
        modifiers: KeyModifiers::empty(),
    });
    let rows = rows(&mut app);

    let shown = &rows[row];
    assert!(shown.contains("…"), "{shown:?}");
    assert!(shown.contains("→  Send Now  ✎  ✕"), "{shown:?}");
    let (_, label) = row_with(&rows, "/compact").expect("label row");
    assert!(!label.contains("Send Now"), "{label:?}");
}

#[test]
fn the_keyboard_row_shows_actions_without_a_pencil_for_labels() {
    let mut app = App::new();
    app.process_command(queue_of(&["message", "/compact"]));
    app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
    let rows = rows(&mut app);

    let (_, label) = row_with(&rows, "/compact").expect("label row");
    assert!(label.contains("→  Send Now     ✕"), "{label:?}");
    assert!(
        row_with(&rows, "Esc back").is_none(),
        "no keys in the header"
    );
}

#[test]
fn the_input_says_when_it_holds_a_queued_message() {
    let mut app = App::new();
    app.process_command(queue_of(&["message"]));
    app.start_queue_edit(1);
    let rows = rows(&mut app);
    assert!(row_with(&rows, "Editing queued message").is_some());
    assert!(row_with(&rows, "Esc to cancel").is_none());
}

#[test]
fn actions_are_clickable_only_while_they_are_drawn() {
    let mut app = App::new();
    app.process_command(queue_of(&["first message", "second message"]));
    let _ = rows(&mut app);
    let hidden = app.queue_areas().rows[0];
    assert_eq!(hidden.id, 1, "rows are named by entry id");
    assert_eq!(
        (hidden.send_now, hidden.edit, hidden.remove),
        (None, None, None),
        "no hit zones for actions not on screen"
    );

    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: hidden.row.x + 2,
        row: hidden.row.y,
        modifiers: KeyModifiers::empty(),
    });
    let _ = rows(&mut app);
    let shown = app.queue_areas().rows[0];
    assert!(shown.send_now.is_some() && shown.edit.is_some() && shown.remove.is_some());
    let other = app.queue_areas().rows[1];
    assert!(other.send_now.is_none(), "only the hovered row has actions");
}

const REPLY: &str = "RE36 replied: Parser done\n(inbox reply 7 from RE36, Reviewer)\nAll green.";

pub(super) fn press(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

#[test]
fn an_inbox_message_shows_its_summary_and_who_sent_it() {
    let mut app = App::new();
    app.process_command(UiCommand::SetQueue(vec![QueuedItemView {
        id: 1,
        text: REPLY.to_string(),
        editable: true,
        urgent: false,
    }]));
    let rows = rows(&mut app);
    let (at, first) = row_with(&rows, "RE36 replied: Parser done").expect("the summary");
    assert!(!first.contains("(inbox"), "{first:?}");
    assert!(
        rows[at + 1].contains("reply from RE36, Reviewer"),
        "{:?}",
        rows[at + 1]
    );
    let (_, header) = row_with(&rows, "1 queued").unwrap();
    assert!(header.contains("· 1 from agents"), "{header:?}");
}

#[test]
fn a_harness_notice_says_what_it_is_about_and_whether_it_is_urgent() {
    let item = |id, text: &str, urgent| QueuedItemView {
        id,
        text: text.to_string(),
        editable: true,
        urgent,
    };
    let mut app = App::new();
    app.process_command(UiCommand::SetQueue(vec![
        item(
            1,
            "Harness notice:\nHeads-up from the merge queue: your queued push of `aura/x` \
             would conflict.\n\nResolve it.",
            true,
        ),
        item(2, REPLY, true),
        item(3, "Harness notice:\nThe job `cargo test` finished.", false),
    ]));
    let rows = rows(&mut app);
    let (at, _) = row_with(&rows, "Your queued push of `aura/x` would conflict.").expect("about");
    assert!(
        rows[at + 1].contains("notice · urgent"),
        "{:?}",
        rows[at + 1]
    );
    let (at, _) = row_with(&rows, "RE36 replied: Parser done").expect("the reply");
    assert!(
        rows[at + 1].contains("reply from RE36, Reviewer · urgent"),
        "{:?}",
        rows[at + 1]
    );
    let (at, _) = row_with(&rows, "The job `cargo test` finished.").expect("the job");
    let detail = &rows[at + 1];
    assert!(detail.contains("notice"), "{detail:?}");
    assert!(
        !detail.contains("urgent") && !detail.contains("your message"),
        "{detail:?}"
    );
    let (_, header) = row_with(&rows, "3 queued").unwrap();
    assert!(header.contains("· 1 from agents · 2 notices"), "{header:?}");
    assert!(
        !rows.iter().any(|row| row.contains("Harness notice:")),
        "{rows:?}"
    );
}

/// The color of the cell where `needle` starts, on a screen of
/// one-column characters.
pub(super) fn fg_of(
    buffer: &ratatui::buffer::Buffer,
    needle: &str,
) -> Option<ratatui::style::Color> {
    (0..buffer.area.height).find_map(|y| {
        let row: String = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        let at = row.find(needle)?;
        let x = u16::try_from(row[..at].chars().count()).ok()?;
        Some(buffer[(x, y)].fg)
    })
}

#[test]
fn an_entry_reads_in_two_tiers_its_headline_then_what_it_is() {
    let mut app = App::new();
    app.process_command(UiCommand::SetQueue(vec![QueuedItemView {
        id: 1,
        text: REPLY.to_string(),
        editable: true,
        urgent: false,
    }]));
    let theme = Theme::cyber();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 30)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, &mut app, &theme))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let colors = &theme.colors;
    assert_eq!(fg_of(buffer, "RE36 replied"), Some(colors.list_primary));
    assert_eq!(
        fg_of(buffer, "reply from RE36"),
        Some(colors.list_secondary)
    );
    assert_eq!(fg_of(buffer, "1 queued"), Some(colors.list_primary));
}

#[test]
fn hovering_either_row_lights_the_entry_and_its_actions_work() {
    let mut app = App::new();
    app.process_command(queue_of(&["first message", "second message"]));
    let _ = rows(&mut app);
    let entry = app.queue_areas().rows[0];
    assert_eq!(entry.row.height, 2, "two rows");
    press(
        &mut app,
        MouseEventKind::Moved,
        (entry.row.x + 4, entry.row.y + 1),
    );
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 30)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, &mut app, &Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let hover = Theme::cyber().colors.surface_hover;
    let x = entry.row.x + 6;
    assert_eq!(buffer[(x, entry.row.y)].bg, hover, "the first row lit");
    assert_eq!(buffer[(x, entry.row.y + 1)].bg, hover, "and the second");
    let shown = app.queue_areas().rows[0];
    let remove = shown.remove.expect("its actions, on the first row");
    assert_eq!(remove.y, entry.row.y);
    press(
        &mut app,
        MouseEventKind::Down(crossterm::event::MouseButton::Left),
        (remove.x, remove.y),
    );
    press(
        &mut app,
        MouseEventKind::Up(crossterm::event::MouseButton::Left),
        (remove.x, remove.y),
    );
    assert!(app.queue().iter().all(|item| item.id != 1), "removed");
}

#[test]
fn more_expands_then_pages_and_the_wheel_shows_the_next_entries() {
    let mut app = App::new();
    let texts: Vec<String> = (1..=14).map(|i| format!("m{i}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    app.process_command(queue_of(&texts));
    let _ = rows_in(&mut app, 50);
    let left = crossterm::event::MouseButton::Left;
    let more = app.queue_areas().more.expect("+N more");
    press(&mut app, MouseEventKind::Down(left), (more.x, more.y));
    let expanded = rows_in(&mut app, 50);
    assert!(row_with(&expanded, "m9 ").is_some(), "expanded");
    assert!(row_with(&expanded, "m10 ").is_none());

    let more = app.queue_areas().more.expect("+N more, expanded");
    press(&mut app, MouseEventKind::Down(left), (more.x, more.y));
    let rows_now = rows_in(&mut app, 50);
    assert!(row_with(&rows_now, "m14 ").is_some(), "the next page");
    assert!(row_with(&rows_now, "m1 ").is_none());

    let entries = app.queue_areas().rows[0].row;
    press(
        &mut app,
        MouseEventKind::ScrollUp,
        (entries.x + 4, entries.y),
    );
    app.end_wheel_gesture();
    press(
        &mut app,
        MouseEventKind::ScrollUp,
        (entries.x + 4, entries.y),
    );
    let back = rows_in(&mut app, 50);
    assert!(row_with(&back, "m4 ").is_some(), "the wheel scrolled back");
    assert!(row_with(&back, "m14 ").is_none());
}

#[test]
fn an_entry_is_dragged_by_its_handle_on_its_second_row() {
    let mut app = App::new();
    app.process_command(queue_of(&["aa", "bb", "cc"]));
    let _ = rows(&mut app);
    let first = app.queue_areas().rows[0].row;
    let last = app.queue_areas().rows[2].row;
    let left = crossterm::event::MouseButton::Left;
    press(
        &mut app,
        MouseEventKind::Down(left),
        (first.x + 2, first.y + 1),
    );
    press(
        &mut app,
        MouseEventKind::Drag(left),
        (last.x + 4, last.y + 1),
    );
    press(&mut app, MouseEventKind::Up(left), (last.x + 4, last.y + 1));
    let order: Vec<u64> = app.queue().iter().map(|item| item.id).collect();
    assert_eq!(order.last(), Some(&1), "{order:?}");
}

#[test]
fn a_click_on_an_entry_opens_it_in_full_where_it_did_nothing() {
    let mut app = App::new();
    app.process_command(queue_of(&["first line\nsecond line\nthird line"]));
    let _ = rows(&mut app);
    let entry = app.queue_areas().rows[0].row;
    let left = crossterm::event::MouseButton::Left;
    press(&mut app, MouseEventKind::Down(left), (entry.x + 4, entry.y));
    press(&mut app, MouseEventKind::Up(left), (entry.x + 4, entry.y));
    let shown = rows(&mut app).join("\n");
    assert!(shown.contains("third line"), "the whole text:\n{shown}");
    assert!(shown.contains("Queued #1"), "titled:\n{shown}");
    assert_eq!(app.queue().len(), 1, "opening sends nothing");
}
