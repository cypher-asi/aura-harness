//! The Notes sidekick in the window: Ctrl+K puts the note's chat in the
//! column right of the note, its conversation and its input box drawn
//! by the window as the chat panel's are.

use super::super::keys::Press;
use super::notes::editing;
use super::*;
use crate::golden::check_crop;
use aura_ui::events::{MessageData, MessageRole, NotesUpdate};
use aura_ui_terminal::view::chat::HostedInput;
use winit::keyboard::{ModifiersState, NamedKey};

fn ctrl(stage: &mut Stage, c: &str) {
    stage.shell.modifiers = ModifiersState::CONTROL;
    stage.shell.key_pressed(&Press::chord(c, c, c), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
}

fn draw(stage: &mut Stage) {
    stage.shell.frame(stage.now);
    stage.shell.frame(stage.now);
}

/// Notes with `Plan.md` open and its chat with `s1` on screen in the
/// column, the keys in the chat's input.
fn chatting() -> Stage {
    let mut stage = editing("# Plan\n- call ana\n");
    ctrl(&mut stage, "k");
    assert!(
        stage.asked().iter().any(|e| e.contains("NewChat")),
        "a chat is asked for"
    );
    let note = aura_core_notes::NoteRef::new(
        aura_core_notes::RootId::new("notes").expect("a root"),
        aura_core_notes::NotePath::new("Plan.md").expect("a path"),
    );
    stage.shell.commands([
        UiCommand::SetAgents(vec![
            agent("a1", "agent01", false),
            agent("s1", "sidekick", false),
        ]),
        UiCommand::Notes(NotesUpdate::ChatStarted {
            note,
            agent: "s1".into(),
        }),
        UiCommand::SetActiveAgent("s1".into()),
        UiCommand::LoadConversation(vec![MessageData::new(
            MessageRole::Assistant,
            "Ask me about this note.",
        )]),
    ]);
    draw(&mut stage);
    stage.asked();
    stage
}

fn hosted(stage: &Stage) -> &HostedInput {
    stage
        .shell
        .tabs
        .front()
        .tui
        .hosted_input()
        .expect("the chat's input is the window's")
}

/// The column right of the note: the cells right of the note's editor.
fn column_x(stage: &Stage) -> u16 {
    let caret = stage.shell.tabs.front().tui.chat_view().expect("a chat");
    caret.body.x
}

#[test]
fn the_chat_and_its_input_are_drawn_by_the_window_in_the_column() {
    let mut stage = chatting();
    let tui = &stage.shell.tabs.front().tui;
    let view = tui.chat_view().expect("the conversation is the window's");
    let input = hosted(&stage).text;
    assert!(input.x >= view.body.x && input.right() <= view.body.right() + 2);
    assert!(view.body.bottom() <= input.y, "the input under the chat");
    let shown = stage.shell.shown_text();
    assert!(shown.contains("Ask me about this note."), "{shown}");
    assert!(shown.contains("Ctrl+T attach"), "the hint under the box");
    // Typed text is painted by the window, not in the cells.
    for c in "tidy".chars() {
        stage
            .shell
            .key_pressed(&Press::typing(&c.to_string()), stage.now);
    }
    draw(&mut stage);
    assert_eq!(stage.shell.tabs.front().tui.input(), "tidy");
    assert_eq!(hosted(&stage).rows[0].text(), "tidy");
    assert!(!stage.shell.text().contains("tidy"), "not in the cells");
    assert!(stage.shell.wants_ime());
    let (caret, _) = stage.shell.ime_area().expect("the input's caret");
    let [x0, _, x1, _] = stage.shell.painter.chat().input().row(0).expect("a row");
    assert!(caret.x > x0 && caret.x < x1);
    let column = column_x(&stage);
    let left = stage
        .shell
        .metrics
        .origin(stage.shell.grid_area(), stage.shell.cols)
        .x
        + f32::from(column) * stage.shell.metrics.cell.width;
    assert!(
        x0 >= left - 1.0,
        "the box is in the column, right of the note"
    );
}

#[test]
fn an_input_method_composes_into_the_chat_and_enter_sends_with_the_note() {
    let mut stage = chatting();
    ctrl(&mut stage, "t");
    draw(&mut stage);
    assert!(stage.shell.shown_text().contains("Plan.md attached"));
    stage.shell.ime_preedit("\u{306b}\u{307b}".into(), None);
    draw(&mut stage);
    let row = hosted(&stage).rows[0].text();
    assert!(
        row.contains('\u{306b}'),
        "composing shows in the box: {row}"
    );
    assert_eq!(stage.shell.tabs.front().tui.input(), "", "not typed yet");
    stage.shell.ime_preedit(String::new(), None);
    stage.shell.ime_commit("\u{65e5}\u{672c}", stage.now);
    assert_eq!(stage.shell.tabs.front().tui.input(), "\u{65e5}\u{672c}");
    // A commit's Enter confirms; the next Enter sends.
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Enter), stage.now);
    let sent = stage.asked();
    let message = sent
        .iter()
        .find(|e| e.starts_with("UserMessage"))
        .expect("the message went out");
    assert!(message.contains("agent_id: \"s1\""), "{message}");
    assert!(message.contains("<file name=\\\"Plan.md\\\">"), "{message}");
    assert!(message.contains("\u{65e5}\u{672c}"), "{message}");
}

#[test]
fn esc_goes_back_to_the_note_which_takes_the_input_method() {
    let mut stage = chatting();
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Escape), stage.now);
    draw(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    let caret = tui.text_caret().expect("the note's caret");
    assert!(caret.x < column_x(&stage), "the caret is the note's");
    assert!(stage.shell.wants_ime());
}

#[test]
fn the_chats_input_box_in_the_column_looks_as_recorded() {
    let mut stage = chatting();
    for c in "tidy the list".chars() {
        stage
            .shell
            .key_pressed(&Press::typing(&c.to_string()), stage.now);
    }
    ctrl(&mut stage, "t");
    stage.shell.dirty = true;
    let pixels = stage.pixels();
    let shell = &stage.shell;
    let input = hosted(&stage).text;
    let (cell, origin) = (
        shell.metrics.cell,
        shell.metrics.origin(shell.grid_area(), shell.cols),
    );
    let bar = crate::tab_bar::height(&shell.metrics);
    // The box's text rows and its bottom border with the hint.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let part = [
        (origin.x + f32::from(input.x.saturating_sub(2)) * cell.width) as u32,
        (bar + origin.y + f32::from(input.y) * cell.height) as u32,
        (origin.x + f32::from(input.right() + 2) * cell.width) as u32,
        (bar + origin.y + f32::from(input.bottom() + 1) * cell.height) as u32,
    ];
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = (shell.window.width as u32, shell.window.height as u32);
    check_crop("notes-sidekick-input", size, &pixels, part);
}
