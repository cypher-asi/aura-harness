//! The `records for this turn` fold under an open thought: it starts
//! closed, opens and closes on a click or `Ctrl+O` as the step rows do,
//! and lists the turn's kernel records, each of which opens its record.

use super::turn_activity::{click_text, read_tool, record_at};
use super::*;
use crate::app::DetailView;
use crate::events::UiCommand;

/// When the clock reads now, in Unix milliseconds.
fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap()
}

/// A finished turn of a thought and a read, with record 1 written before
/// its prompt and records 2 and 3 during it, its group and its thought
/// opened so the records row shows. Returns when the turn's records were
/// stamped.
fn turn_with_open_thought(app: &mut crate::App) -> u64 {
    app.process_command(UiCommand::NewRecord(record_at(1, 1_000)));
    submit_message(app, "fix it");
    let now = now_ms();
    app.process_command(UiCommand::NewRecord(record_at(2, now)));
    app.process_command(UiCommand::NewRecord(record_at(3, now + 5)));
    app.process_command(UiCommand::StartThinking);
    app.process_command(UiCommand::FinishThinking);
    read_tool(app, "t1", "src/main.rs");
    app.process_command(UiCommand::Complete);
    click_text(app, "2 steps");
    click_text(app, "Thought");
    now
}

fn screen(app: &mut crate::App) -> String {
    render_rows(app, 120).join("\n")
}

fn ctrl_o(app: &mut crate::App) {
    app.handle_key(crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Char('o'),
        crossterm::event::KeyModifiers::CONTROL,
    ));
}

#[test]
fn the_records_row_starts_closed_and_lists_nothing() {
    let mut app = crate::App::new();
    turn_with_open_thought(&mut app);

    let closed = screen(&mut app);
    assert!(closed.contains("the model shared no reasoning"), "{closed}");
    assert!(closed.contains("▸  records for this turn"), "{closed}");
    assert!(!closed.contains("#2  UserPrompt"), "{closed}");
    assert_eq!(app.detail_view(), None);
}

#[test]
fn a_click_opens_the_turns_records_and_another_closes_them() {
    let mut app = crate::App::new();
    turn_with_open_thought(&mut app);

    click_text(&mut app, "records for this turn");
    let open = screen(&mut app);
    assert_eq!(app.detail_view(), None, "it folds in place:\n{open}");
    assert!(open.contains("▾  records for this turn"), "{open}");
    assert!(open.contains("#2  UserPrompt"), "{open}");
    assert!(open.contains("#3  UserPrompt"), "{open}");
    assert!(
        !open.contains("#1  UserPrompt"),
        "before the prompt:\n{open}"
    );
    let rows = render_rows(&mut app, 120);
    let at = |needle: &str| rows.iter().position(|row| row.contains(needle)).unwrap();
    assert_eq!(at("#2  UserPrompt"), at("records for this turn") + 1);
    assert_eq!(at("#3  UserPrompt"), at("#2  UserPrompt") + 1);

    click_text(&mut app, "records for this turn");
    let closed = screen(&mut app);
    assert!(closed.contains("▸  records for this turn"), "{closed}");
    assert!(!closed.contains("#2  UserPrompt"), "{closed}");
}

#[test]
fn a_listed_record_opens_in_the_kernel_view() {
    let mut app = crate::App::new();
    turn_with_open_thought(&mut app);

    click_text(&mut app, "records for this turn");
    click_text(&mut app, "#3  UserPrompt");
    assert_eq!(app.detail_view(), Some(&DetailView::Record));
    assert_eq!(app.selected_record(), 2);
}

#[test]
fn ctrl_o_opens_the_records_row_and_closes_it() {
    let mut app = crate::App::new();
    turn_with_open_thought(&mut app);

    ctrl_o(&mut app);
    let open = screen(&mut app);
    assert!(open.contains("▾  records for this turn"), "{open}");
    assert!(open.contains("#2  UserPrompt"), "{open}");

    ctrl_o(&mut app);
    let closed = screen(&mut app);
    assert!(!closed.contains("records for this turn"), "{closed}");
    assert!(!closed.contains("#2  UserPrompt"), "{closed}");
}

#[test]
fn a_record_written_while_the_list_is_open_shows_on_the_next_frame() {
    let mut app = crate::App::new();
    let now = turn_with_open_thought(&mut app);
    click_text(&mut app, "records for this turn");
    assert!(!screen(&mut app).contains("#4  UserPrompt"));

    app.process_command(UiCommand::NewRecord(record_at(4, now + 10)));
    let later = screen(&mut app);
    assert!(later.contains("#4  UserPrompt"), "{later}");
}

#[test]
fn an_open_list_with_no_records_says_so() {
    let mut app = crate::App::new();
    submit_message(&mut app, "fix it");
    app.process_command(UiCommand::StartThinking);
    app.process_command(UiCommand::FinishThinking);
    read_tool(&mut app, "t1", "src/main.rs");
    app.process_command(UiCommand::Complete);
    click_text(&mut app, "2 steps");
    click_text(&mut app, "Thought");
    click_text(&mut app, "records for this turn");

    let open = screen(&mut app);
    // The chat's column cuts the note at this width.
    assert!(open.contains("no kernel records for thi"), "{open}");
}
