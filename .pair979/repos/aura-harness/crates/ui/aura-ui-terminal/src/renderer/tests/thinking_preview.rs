//! While the model thinks, the chat previews its thought under the
//! `⬢ Thinking…` working line: the last six rows of it, muted, as it
//! streams, then a `▸ show all thinking` row (`thinking_fold.rs`). The step itself stays folded, as does a running group it is
//! in. Once the thought ends, a tool runs or the reply streams, the
//! preview goes; opened, the step shows the thought itself and the
//! preview steps aside. It shows in an agent's chat and a channel's, and
//! the front end drawing the chat gets it with the working line.

use super::channels::channels_app;
use super::*;
use crate::events::{ToolData, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The chat drawn as rows, and the row of the working line.
fn drawn(app: &mut crate::App) -> (Vec<String>, String, Option<usize>) {
    let rows = render_rows(app, 120);
    let screen = rows.join("\n");
    let working = rows.iter().position(|row| row.contains("⬢ Thinking…"));
    (rows, screen, working)
}

/// Assert the rows under the working line are `want`, in order.
fn assert_preview(app: &mut crate::App, want: &[&str]) {
    let (rows, screen, working) = drawn(app);
    let working = working.unwrap_or_else(|| panic!("no working line:\n{screen}"));
    for (i, text) in want.iter().enumerate() {
        let row = &rows[working + 1 + i];
        assert!(row.contains(text), "row {i} not {text:?}:\n{screen}");
    }
}

/// Assert nothing of `thought` shows under the working line, if any.
fn assert_no_preview(app: &mut crate::App, thought: &str) {
    let (rows, screen, working) = drawn(app);
    if let Some(working) = working {
        let under = rows.get(working + 1).map_or("", String::as_str);
        assert!(!under.contains(thought), "previewed:\n{screen}");
    }
}

fn think(app: &mut crate::App, text: &str) {
    app.process_command(UiCommand::AppendThinking(text.to_string()));
}

fn run_tool(app: &mut crate::App, id: &str) {
    app.process_command(UiCommand::ShowTool(ToolData {
        id: id.into(),
        name: "run_command".into(),
        args: r#"{"shell_script":"rg claim"}"#.into(),
    }));
}

#[test]
fn the_last_rows_of_the_thought_stream_in_under_the_working_line() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "idea 1\nidea 2\n\nidea 3\n");
    assert_preview(
        &mut app,
        &["idea 1", "idea 2", "idea 3", "show all thinking"],
    );
    think(&mut app, "idea 4\nidea 5\nidea 6\nidea 7\nidea 8");
    assert_preview(
        &mut app,
        &["idea 3", "idea 4", "idea 5", "idea 6", "idea 7", "idea 8"],
    );
    let (rows, screen, working) = drawn(&mut app);
    assert!(!screen.contains("idea 1"), "only the last rows:\n{screen}");
    assert!(!screen.contains("idea 2"), "only the last rows:\n{screen}");
    let toggle = &rows[working.expect("the working line") + 7];
    assert!(toggle.contains("▸ show all thinking"), "{screen}");
    // The step itself stays folded: the thought shows once.
    assert_eq!(screen.matches("idea 8").count(), 1, "{screen}");
}

#[test]
fn a_long_line_wraps_inside_the_chat_and_shows_its_last_rows() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    let words: Vec<String> = (0..120).map(|i| format!("word{i:03}")).collect();
    think(&mut app, &words.join(" "));
    let (rows, screen, working) = drawn(&mut app);
    let working = working.expect("the working line");
    let text = app.areas.chat_text.expect("the chat is drawn");
    let columns = usize::from(text.x)..usize::from(text.right());
    for row in &rows[working + 1..=working + 6] {
        let outside: String = (row.chars().enumerate())
            .filter(|(x, _)| !columns.contains(x))
            .map(|(_, c)| c)
            .collect();
        assert!(!outside.contains("word"), "wrapped in:\n{screen}");
        assert!(row.contains("word"), "{screen}");
    }
    assert!(rows[working + 6].contains("word119"), "{screen}");
    assert!(!screen.contains("word000"), "{screen}");
}

#[test]
fn the_preview_goes_once_the_thought_ends_a_tool_runs_or_the_reply_streams() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "look in the fleet");
    assert_preview(&mut app, &["look in the fleet"]);
    app.process_command(UiCommand::FinishThinking);
    assert_no_preview(&mut app, "look in the fleet");

    think(&mut app, "now the tests");
    assert_preview(&mut app, &["now the tests"]);
    run_tool(&mut app, "t1");
    assert_no_preview(&mut app, "now the tests");

    app.process_command(UiCommand::StartThinking);
    think(&mut app, "write it up");
    app.process_command(UiCommand::StartStreaming);
    app.process_command(UiCommand::AppendText("Found it.".into()));
    let (_, screen, working) = drawn(&mut app);
    assert!(working.is_none(), "the reply streams:\n{screen}");
}

#[test]
fn a_thought_in_a_folded_running_group_is_previewed_and_the_group_stays_folded() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    run_tool(&mut app, "t1");
    app.process_command(UiCommand::CompleteTool {
        id: "t1".into(),
        result: "fleet/claim.rs".into(),
        success: true,
    });
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "claim lives in the fleet");
    assert_preview(&mut app, &["claim lives in the fleet"]);
    let (_, screen, _) = drawn(&mut app);
    assert!(
        screen.contains(" · step 2"),
        "the group's summary:\n{screen}"
    );
    assert!(!screen.contains("Ran rg claim"), "folded:\n{screen}");
}

#[test]
fn an_opened_thought_is_shown_by_its_step_not_previewed() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "claim lives in the fleet");
    app.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL));
    let (_, screen, _) = drawn(&mut app);
    assert_eq!(
        screen.matches("claim lives in the fleet").count(),
        1,
        "{screen}"
    );
    assert_no_preview(&mut app, "claim lives in the fleet");
}

#[test]
fn a_channels_chat_previews_its_coordinators_thought() {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    let send = |app: &mut crate::App, command: UiCommand| {
        app.process_command(UiCommand::ForAgent {
            agent_id: "co".to_string(),
            command: Box::new(command),
        });
    };
    send(&mut app, UiCommand::TurnStarted { prompt: None });
    send(&mut app, UiCommand::StartThinking);
    send(
        &mut app,
        UiCommand::AppendThinking("plan the release".into()),
    );
    assert!(app.member_chat().is_none(), "the channel's chat");
    assert_preview(&mut app, &["plan the release"]);
}

#[test]
fn the_front_end_gets_the_preview_with_the_working_line() {
    let mut app = crate::App::new();
    app.set_host_chat(true);
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "one\ntwo\nthree\nfour\nfive\nsix\nseven");
    render_rows_sized(&mut app, 120, 40);
    let view = app.chat_view().expect("handed over");
    let tail: Vec<String> = (view.tail.iter())
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect();
    assert_eq!(tail.len(), 8, "the line, six rows, the toggle: {tail:?}");
    assert!(tail[0].contains("Thinking…"), "{tail:?}");
    let want = ["two", "three", "four", "five", "six", "seven"];
    for (row, want) in tail[1..7].iter().zip(want) {
        assert_eq!(row.trim(), want, "{tail:?}");
    }
    assert!(tail[7].ends_with("show all thinking"), "{tail:?}");
    assert_eq!(view.thought.map(|thought| thought.row), Some(7));
}
