//! "Finished to-dos" opens whatever sits under it: in a channel that is
//! mostly the merges that landed, with no closed item at all. The opened
//! history starts at its own row, past the merges still open, and the
//! wheel scrolls through all of it.

use super::channel_queue::{send_queue, zode_queue};
use super::channels::channels_app;
use super::todo_drawer_merges::{just_now, ours};
use super::*;
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView, TodoState, UiCommand};
use crossterm::event::{MouseButton, MouseEventKind};

const WIDTH: u16 = 160;
const HEIGHT: u16 = 40;

/// `count` merges of `#zode` that landed a minute ago, newest first.
fn landed(count: usize) -> Vec<MergeEntryView> {
    (0..count)
        .rev()
        .map(|i| MergeEntryView {
            finished_at: Some(just_now()),
            merged: Some("9f8e7d6".to_string()),
            ..ours(
                &format!("m{i}"),
                &format!("done/b{i}"),
                MergeStateView::Merged,
            )
        })
        .collect()
}

/// `#zode`'s coordinator chat with one item still to do, no closed item,
/// 96 landed merges and, when `open`, a merge under test and one waiting.
fn channel(open: bool) -> crate::App {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.process_command(UiCommand::ForAgent {
        agent_id: "co".to_string(),
        command: Box::new(UiCommand::SetTodos(vec![todo(
            "Wire the tokens",
            TodoState::Pending,
        )])),
    });
    let mut entries = Vec::new();
    if open {
        entries.push(ours("q9", "feat/tokens", MergeStateView::Queued));
        entries.push(ours("q3", "feat/lexer", MergeStateView::Running));
    }
    entries.extend(landed(96));
    send_queue(
        &mut app,
        MergeQueueView {
            entries,
            ..zode_queue()
        },
    );
    app
}

fn draw(app: &mut crate::App) -> Vec<String> {
    render_rows_sized(app, WIDTH, HEIGHT)
}

/// The row of the drawer's header.
fn header(rows: &[String]) -> usize {
    line_with(rows, "TO-DO")
}

/// A left click where `needle` starts.
fn click(app: &mut crate::App, rows: &[String], needle: &str) {
    let y = line_with(rows, needle);
    let x = char_column(&rows[y], needle);
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

/// Turn the wheel down over the drawer's rows `notches` times.
fn wheel_down(app: &mut crate::App, notches: usize) -> Vec<String> {
    let mut rows = draw(app);
    for _ in 0..notches {
        let y = header(&rows);
        let x = char_column(&rows[y], "TO-DO");
        let at = (u16::try_from(x).unwrap(), u16::try_from(y + 2).unwrap());
        mouse_at(app, MouseEventKind::ScrollDown, at);
        app.end_wheel_gesture();
        rows = draw(app);
    }
    rows
}

#[test]
fn test_a_click_on_finished_opens_landed_merges_with_no_closed_item() {
    let mut app = channel(false);
    let rows = draw(&mut app);
    let screen = rows.join("\n");
    assert!(screen.contains("▸  Finished to-dos  96"), "{screen}");
    assert!(!screen.contains("(m0)"), "folded: {screen}");

    click(&mut app, &rows, "Finished to-dos");
    assert!(app.todo_history_open(), "the click opened it");
    let open = draw(&mut app);
    let screen = open.join("\n");
    assert!(screen.contains("▾  Finished to-dos"), "{screen}");
    assert!(screen.contains("Land b0 (m0)"), "{screen}");

    let end = wheel_down(&mut app, 200);
    let screen = end.join("\n");
    assert!(
        screen.contains("Land b95 (m95)"),
        "scrolled to the last: {screen}"
    );
    assert!(!screen.contains("(m0)"), "{screen}");
}

#[test]
fn test_alt_h_opens_a_history_of_merges_alone() {
    let mut app = channel(false);
    assert!(app.toggle_todo_history());
    assert!(app.todo_history_open());
}

#[test]
fn test_the_opened_history_starts_at_its_row_past_the_open_merges() {
    let mut app = channel(true);
    let rows = draw(&mut app);
    click(&mut app, &rows, "Finished to-dos");
    let open = draw(&mut app);
    let screen = open.join("\n");
    let at = header(&open);
    let history = line_with(&open, "▾  Finished to-dos");
    assert!(history <= at + 2, "the history row first: {screen}");
    assert!(!screen.contains("Land lexer (q3)"), "{screen}");
    assert!(screen.contains("Land b0 (m0)"), "{screen}");
}
