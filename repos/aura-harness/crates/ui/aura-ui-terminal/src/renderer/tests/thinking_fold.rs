//! `▸ show all thinking` under the preview of the running thought opens
//! the whole thought in the conversation, with the other thoughts of its
//! run of steps and their group, and `▾ hide thinking` folds them back to
//! the preview. While open, the thought keeps streaming, and the next
//! thought of the run starts open.

use super::*;
use crate::events::{ToolData, UiCommand};
use crate::view::chat::ChatAction;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// The chat drawn tall enough for a whole thought, as text.
fn screen(app: &mut crate::App) -> String {
    render_rows_sized(app, 120, 80).join("\n")
}

/// Click the row reading `label` in the chat drawn 120 by 80.
fn click(app: &mut crate::App, label: &str) {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 80)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &test_theme()))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    let row = row_of(&buffer, label);
    let (column, _) = find_cell(&buffer, row, label).unwrap();
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        app.handle_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::empty(),
        });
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
    app.process_command(UiCommand::CompleteTool {
        id: id.into(),
        result: "fleet/claim.rs".into(),
        success: true,
    });
}

/// Lines `line 01` to `line {last}` of a thought.
fn numbered(from: usize, last: usize) -> String {
    (from..=last)
        .map(|i| format!("line {i:02}\n"))
        .collect::<String>()
}

#[test]
fn show_all_opens_the_whole_thought_which_streams_on_until_hidden() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, &numbered(1, 20));
    let text = screen(&mut app);
    assert!(!text.contains("line 01"), "a preview only:\n{text}");
    assert!(text.contains("▸ show all thinking"), "{text}");

    click(&mut app, "show all thinking");
    let text = screen(&mut app);
    for i in 1..=20 {
        let line = format!("line {i:02}");
        assert_eq!(text.matches(&line).count(), 1, "{line} once:\n{text}");
    }
    assert!(text.contains("▾ hide thinking"), "{text}");
    assert!(!text.contains("show all thinking"), "{text}");

    think(&mut app, "line 21\n");
    let text = screen(&mut app);
    assert_eq!(text.matches("line 21").count(), 1, "streams in:\n{text}");
    assert!(text.contains("line 01"), "still whole:\n{text}");

    click(&mut app, "hide thinking");
    let text = screen(&mut app);
    assert!(!text.contains("line 15"), "the preview again:\n{text}");
    for i in 16..=21 {
        assert!(text.contains(&format!("line {i:02}")), "{text}");
    }
    assert!(text.contains("▸ show all thinking"), "{text}");
}

#[test]
fn in_a_folded_running_group_show_all_opens_the_group_and_its_thoughts() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "the earlier thought");
    app.process_command(UiCommand::FinishThinking);
    run_tool(&mut app, "t1");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "the running thought");
    let text = screen(&mut app);
    assert!(!text.contains("Ran rg claim"), "folded:\n{text}");
    assert!(!text.contains("the earlier thought"), "{text}");
    assert_eq!(text.matches("the running thought").count(), 1, "{text}");

    click(&mut app, "show all thinking");
    let text = screen(&mut app);
    assert!(text.contains("Ran rg claim"), "the group opens:\n{text}");
    assert!(text.contains("the earlier thought"), "{text}");
    assert_eq!(text.matches("the running thought").count(), 1, "{text}");
    assert!(text.contains("▾ hide thinking"), "{text}");

    click(&mut app, "hide thinking");
    let text = screen(&mut app);
    assert!(!text.contains("Ran rg claim"), "folded again:\n{text}");
    assert!(!text.contains("the earlier thought"), "{text}");
    assert!(text.contains("▸ show all thinking"), "{text}");
}

#[test]
fn the_next_thought_after_a_tool_starts_open() {
    let mut app = crate::App::new();
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "plan a");
    click(&mut app, "show all thinking");
    app.process_command(UiCommand::FinishThinking);
    run_tool(&mut app, "t1");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "plan b");
    for _ in 0..2 {
        let text = screen(&mut app);
        assert_eq!(text.matches("plan a").count(), 1, "{text}");
        assert_eq!(text.matches("plan b").count(), 1, "{text}");
        assert!(text.contains("▾ hide thinking"), "{text}");
    }
}

#[test]
fn a_stale_toggle_does_nothing() {
    let mut app = crate::App::new();
    app.set_host_chat(true);
    submit_message(&mut app, "where is claim");
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "plan a");
    render_rows_sized(&mut app, 120, 40);
    let block = (app.chat_view().and_then(|view| view.thought))
        .expect("the toggle row")
        .block;
    assert!(!app.chat_action(ChatAction::ToggleThought { block: block + 1 }));
    app.process_command(UiCommand::FinishThinking);
    assert!(!app.chat_action(ChatAction::ToggleThought { block }));
    app.process_command(UiCommand::StartThinking);
    think(&mut app, "plan b");
    assert!(!app.chat_action(ChatAction::ToggleThought { block }));
    render_rows_sized(&mut app, 120, 40);
    let tail = &app.chat_view().expect("handed over").tail;
    let last: String = (tail.last().expect("the toggle row").spans.iter())
        .map(|span| span.content.as_ref())
        .collect();
    assert!(last.ends_with("show all thinking"), "{last:?}");
}
