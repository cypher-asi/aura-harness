//! The working line opens the running tool call while one runs: a click
//! on `Running run_command…` opens the call's step and the group it is
//! in, its input and its output coming in as it arrives, and a second
//! click folds them. The step stays open once the call ends, and then
//! shows what any open finished step shows. While the model thinks, the
//! working line opens the turn's records as before.

use super::*;
use crate::events::{ToolData, UiCommand};
use crate::view::chat::ChatAction;

const COMMAND: &str = r#"{"shell_script":"cargo test -p queue","cwd":"repos/harness"}"#;

fn screen(app: &mut crate::App) -> String {
    render_rows_sized(app, 120, 80).join("\n")
}

fn start_tool(app: &mut crate::App, id: &str, args: &str) {
    app.process_command(UiCommand::ShowTool(ToolData {
        id: id.into(),
        name: "run_command".into(),
        args: args.into(),
    }));
}

fn finish_tool(app: &mut crate::App, id: &str, result: &str) {
    app.process_command(UiCommand::CompleteTool {
        id: id.into(),
        result: result.into(),
        success: true,
    });
}

fn output(app: &mut crate::App, id: &str, chunk: &str) {
    app.process_command(UiCommand::ToolOutput {
        id: id.into(),
        chunk: chunk.into(),
    });
}

#[test]
fn a_click_on_the_working_line_opens_the_running_call_and_its_output_comes_in() {
    let mut app = crate::App::new();
    submit_message(&mut app, "test the queue");
    start_tool(&mut app, "t1", COMMAND);
    let text = screen(&mut app);
    assert!(text.contains("Running run_command…"), "{text}");
    assert!(!text.contains("No output yet."), "folded:\n{text}");

    click_label(&mut app, "Running run_command");
    let text = screen(&mut app);
    assert!(text.contains("tool: run_command"), "{text}");
    assert!(text.contains("$ cargo test -p queue"), "{text}");
    assert!(text.contains("in repos/harness"), "{text}");
    assert!(text.contains("No output yet."), "{text}");

    output(&mut app, "t1", "Compiling queue\nrunning 12 tests\n");
    let text = screen(&mut app);
    assert!(text.contains("running 12 tests"), "it comes in:\n{text}");
    assert!(!text.contains("No output yet."), "{text}");

    click_label(&mut app, "Running run_command");
    let text = screen(&mut app);
    assert!(!text.contains("running 12 tests"), "folded:\n{text}");
    assert!(!text.contains("tool: run_command"), "{text}");
}

#[test]
fn the_call_stays_open_once_it_ends_and_shows_its_result() {
    let mut app = crate::App::new();
    submit_message(&mut app, "test the queue");
    start_tool(&mut app, "t1", COMMAND);
    click_label(&mut app, "Running run_command");
    output(&mut app, "t1", "running 12 tests\n");
    finish_tool(&mut app, "t1", "test result: ok. 12 passed");
    let text = screen(&mut app);
    assert!(text.contains("tool: run_command"), "still open:\n{text}");
    assert!(text.contains("$ cargo test -p queue"), "{text}");
    assert!(text.contains("test result: ok. 12 passed"), "{text}");
    assert!(!text.contains("No output yet."), "{text}");
}

#[test]
fn in_a_folded_running_group_the_working_line_opens_the_group_and_the_call() {
    let mut app = crate::App::new();
    submit_message(&mut app, "test the queue");
    start_tool(&mut app, "t1", r#"{"shell_script":"rg claim"}"#);
    finish_tool(&mut app, "t1", "fleet/claim.rs");
    start_tool(&mut app, "t2", COMMAND);
    let text = screen(&mut app);
    assert!(!text.contains("Ran rg claim"), "folded:\n{text}");

    click_label(&mut app, "Running run_command");
    let text = screen(&mut app);
    assert!(text.contains("Ran rg claim"), "the group opens:\n{text}");
    assert!(text.contains("No output yet."), "and the call:\n{text}");

    click_label(&mut app, "Running run_command");
    let text = screen(&mut app);
    assert!(!text.contains("Ran rg claim"), "folded again:\n{text}");
}

#[test]
fn the_front_end_gets_the_row_while_a_call_runs_and_toggles_it() {
    let mut app = crate::App::new();
    app.set_host_chat(true);
    submit_message(&mut app, "test the queue");
    app.process_command(UiCommand::StartThinking);
    app.process_command(UiCommand::AppendThinking("plan".into()));
    render_rows_sized(&mut app, 120, 40);
    let view = app.chat_view().expect("handed over");
    assert_eq!(view.tool, None, "thinking: the line opens the records");
    app.process_command(UiCommand::FinishThinking);

    start_tool(&mut app, "t1", COMMAND);
    render_rows_sized(&mut app, 120, 40);
    let row = app.chat_view().and_then(|view| view.tool).expect("the row");
    assert_eq!(row.row, 0, "the working line");
    assert!(!app.chat_action(ChatAction::ToggleRunningTool {
        block: row.block + 1
    }));
    assert!(app.chat_action(ChatAction::ToggleRunningTool { block: row.block }));
    render_rows_sized(&mut app, 120, 40);
    let shown = format!("{:?}", app.chat_view().expect("handed over").doc);
    assert!(shown.contains("No output yet."), "{shown}");

    finish_tool(&mut app, "t1", "ok");
    assert!(
        !app.chat_action(ChatAction::ToggleRunningTool { block: row.block }),
        "nothing runs: stale"
    );
}
