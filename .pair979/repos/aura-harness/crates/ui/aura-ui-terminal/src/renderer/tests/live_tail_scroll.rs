//! The live rows under the chat's last message (the `⬢ Thinking…` or
//! `⬢ Running …` working line, the running thought's preview and its
//! `show all thinking` row) are part of the conversation: they scroll
//! with it, row for row, and leave the screen when the user scrolls up
//! far enough, never held on the body's bottom over the history. The
//! `↓ N lines below` count takes them in. Following the end, they show
//! as the thought grows.

use super::chat_edge_gaps::notes;
use super::*;
use crate::events::{ToolData, UiCommand};

const WIDTH: u16 = 100;
const HEIGHT: u16 = 30;

/// The working line of a turn thinking.
const THINKING: &str = "⬢ Thinking…";

/// The working line of a turn running a command.
const RUNNING: &str = "⬢ Running";

/// [`notes`] with a message sent and its turn thinking `lines` lines.
fn thinking(lines: usize) -> crate::App {
    let mut app = notes();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, 0, lines);
    app
}

/// [`notes`] with a message sent and its turn running a command.
fn running_command() -> crate::App {
    let mut app = notes();
    submit_message(&mut app, "run the tests");
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "t1".into(),
        name: "run_command".into(),
        args: r#"{"shell_script":"cargo test --workspace"}"#.into(),
    }));
    app
}

/// Think lines `from..from + count`, a line each.
fn think(app: &mut crate::App, from: usize, count: usize) {
    let text: String = (from..from + count)
        .map(|i| format!("idea {i:02}\n"))
        .collect();
    app.process_command(UiCommand::AppendThinking(text));
}

fn draw(app: &mut crate::App) -> Vec<String> {
    render_rows_sized(app, WIDTH, HEIGHT)
}

/// The screen row showing `needle`, if any.
fn row_showing(rows: &[String], needle: &str) -> Option<usize> {
    rows.iter().position(|row| row.contains(needle))
}

/// The `N` of `↓ N lines below` (`↓ 1 line below`), when the label shows.
fn lines_below(rows: &[String]) -> Option<usize> {
    let row = rows.iter().find(|row| row.contains(" below"))?;
    let before = row.split(" line").next()?;
    before.split_whitespace().last()?.parse().ok()
}

/// Scroll `app` up a row at a time from its end: while `working` shows
/// it moves down a row each time, as the history does; once it is off
/// the screen nothing of the tail shows and the count of lines below
/// takes in its `tail_rows`.
fn assert_scrolls_with_the_history(app: &mut crate::App, working: &str, tail_rows: usize) {
    let rows = draw(app);
    let at_end = row_showing(&rows, working)
        .unwrap_or_else(|| panic!("the working line at the end:\n{}", rows.join("\n")));
    let mut left = false;
    for step in 1..=HEIGHT as usize {
        app.scroll_up(1);
        let rows = draw(app);
        let screen = rows.join("\n");
        match row_showing(&rows, working) {
            Some(row) => {
                assert!(!left, "came back {step} rows up:\n{screen}");
                assert_eq!(row, at_end + step, "{step} rows up:\n{screen}");
            }
            None => {
                left = true;
                assert!(!screen.contains("idea "), "{step} rows up:\n{screen}");
                assert!(!screen.contains("show all thinking"), "{screen}");
                let below = lines_below(&rows).unwrap_or_else(|| panic!("no count:\n{screen}"));
                assert!(below >= tail_rows, "{below} lines below:\n{screen}");
            }
        }
    }
    assert!(left, "the working line left the screen");
}

#[test]
fn scrolled_up_the_thinking_rows_move_with_the_history_and_leave_the_screen() {
    let mut app = thinking(4);
    // The working line, four rows of thought and the toggle row.
    assert_scrolls_with_the_history(&mut app, THINKING, 6);
}

#[test]
fn scrolled_up_a_running_command_line_moves_with_the_history_and_leaves_the_screen() {
    let mut app = running_command();
    assert_scrolls_with_the_history(&mut app, RUNNING, 1);
}

#[test]
fn scrolled_up_the_view_holds_still_as_the_thought_grows() {
    let mut app = thinking(2);
    draw(&mut app);
    app.scroll_up(40);
    let rows = draw(&mut app);
    let note = (0..40)
        .map(|i| format!("note {i:02}"))
        .find(|note| row_showing(&rows, note).is_some())
        .expect("a note shows");
    let before = row_showing(&rows, &note);
    for more in 0..4 {
        think(&mut app, 2 + more * 2, 2);
        let rows = draw(&mut app);
        let screen = rows.join("\n");
        assert_eq!(row_showing(&rows, &note), before, "moved:\n{screen}");
        assert!(row_showing(&rows, THINKING).is_none(), "{screen}");
    }
}

#[test]
fn following_the_thinking_rows_show_as_the_thought_grows() {
    let mut app = thinking(1);
    for more in 0..6 {
        let rows = draw(&mut app);
        let screen = rows.join("\n");
        let working = row_showing(&rows, THINKING).expect(&screen);
        let toggle = row_showing(&rows, "show all thinking").expect(&screen);
        assert!(working < toggle, "{screen}");
        assert!(
            row_showing(&rows, &format!("idea {more:02}")).is_some(),
            "{screen}"
        );
        assert!(lines_below(&rows).is_none(), "following:\n{screen}");
        think(&mut app, 1 + more, 1);
    }
}
