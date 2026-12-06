//! The working line in the native chat while a tool call runs: a click on
//! it opens the call in the conversation, its command and `No output
//! yet.`, then its output as it arrives; once the call ends it stays
//! open on its result, and while it runs a second click folds it.

use super::native_chat::{click, native};
use super::native_follow::view;
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::ToolData;

/// Click the working line where it was last painted.
fn click_working_line(stage: &mut Stage) {
    let chat = stage.shell.painter.chat();
    let at = chat.tool_point().expect("the working line is painted");
    assert!(
        matches!(chat.hit(at), Some(ChatHit::RunningTool { .. })),
        "the line is under the pointer"
    );
    click(stage, at);
    stage.draw();
    stage.draw();
}

/// What the conversation's blocks read on screen.
fn shown(stage: &Stage) -> String {
    stage.shell.painter.chat().shown_text(&view(stage).doc)
}

fn output(stage: &mut Stage, chunk: &str) {
    stage.shell.commands([UiCommand::ToolOutput {
        id: "t1".into(),
        chunk: chunk.into(),
    }]);
    stage.draw();
    stage.draw();
}

#[test]
fn a_click_on_the_working_line_opens_the_running_call_live() {
    let mut stage = native();
    stage.shell.commands([
        UiCommand::TurnStarted { prompt: None },
        UiCommand::ShowTool(ToolData {
            id: "t1".into(),
            name: "run_command".into(),
            args: r#"{"shell_script":"cargo test -p queue"}"#.into(),
        }),
    ]);
    stage.draw();
    stage.draw();
    assert!(!shown(&stage).contains("No output yet."), "folded");

    click_working_line(&mut stage);
    let text = shown(&stage);
    assert!(text.contains("$ cargo test -p queue"), "{text}");
    assert!(text.contains("in the workspace root"), "{text}");
    assert!(text.contains("No output yet."), "{text}");

    output(&mut stage, "running 12 tests\n");
    let text = shown(&stage);
    assert!(text.contains("running 12 tests"), "it comes in: {text}");
    assert!(!text.contains("No output yet."), "{text}");

    click_working_line(&mut stage);
    assert!(!shown(&stage).contains("running 12 tests"), "folded again");

    click_working_line(&mut stage);
    stage.shell.commands([UiCommand::CompleteTool {
        id: "t1".into(),
        result: "test result: ok. 12 passed".into(),
        success: true,
    }]);
    stage.draw();
    stage.draw();
    let text = shown(&stage);
    assert!(
        text.contains("test result: ok. 12 passed"),
        "open on its result: {text}"
    );
    assert!(text.contains("tool: run_command"), "{text}");
}
