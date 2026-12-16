//! Paste at the TERMINAL tab's prompt (`app/paste_routes.rs`): every key
//! that pastes, the text menu anywhere in the terminal, the middle click,
//! and what is pasted landing in the prompt whole, run only by Enter.

use super::*;
use crate::app::{ChatTab, MenuTarget};
use crate::clipboard::{Clipboard, Peek};
use crate::events::{UiCommand, UiEvent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use tokio::sync::mpsc::Receiver;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

/// The TERMINAL tab with `echo hi` run and its output on screen, a
/// clipboard that holds something, and the events the app sends.
fn terminal() -> (crate::App, Receiver<UiEvent>) {
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let mut app = app_with_model(None).with_event_sender(tx);
    app.set_shell_prompt("$ ");
    app.set_clipboard_peek(|| Peek::Filled);
    submit_message(&mut app, "$echo hi");
    app.process_command(UiCommand::CommandFinished {
        output: "hi\n".to_string(),
        exit_code: None,
    });
    app.process_command(UiCommand::Complete);
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    assert_eq!(ran(&mut rx), ["echo hi"]);
    (app, rx)
}

/// The commands the app asked to run since last asked.
fn ran(rx: &mut Receiver<UiEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::RunCommand { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

/// The cell where `needle` starts on the terminal's screen.
fn cell_of(app: &mut crate::App, needle: &str) -> (u16, u16) {
    let buffer = render_buffer(app, 120);
    let row = row_of(&buffer, needle);
    let (column, _) = find_cell(&buffer, row, needle).expect(needle);
    (column, row)
}

#[test]
fn every_paste_key_pastes_at_the_terminal_prompt() {
    let paste_keys = [
        ("Ctrl+V", KeyCode::Char('v'), KeyModifiers::CONTROL),
        (
            "Ctrl+Shift+V",
            KeyCode::Char('V'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
        (
            "Ctrl+Shift+V, reported lower case",
            KeyCode::Char('v'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
        ("Cmd+V", KeyCode::Char('v'), KeyModifiers::SUPER),
        ("Shift+Insert", KeyCode::Insert, KeyModifiers::SHIFT),
    ];
    for (name, code, modifiers) in paste_keys {
        let (mut app, mut rx) = terminal();
        type_text(&mut app, "ls ");
        app.handle_key(KeyEvent::new(code, modifiers));
        assert!(app.take_paste_request(), "{name} asks for the clipboard");
        assert_eq!(app.input(), "ls ", "{name} types nothing itself");
        app.paste_clipboard(Ok(Clipboard::Text("-la".to_string())));
        assert_eq!(app.input(), "ls -la", "{name}: the paste is at the prompt");
        assert!(ran(&mut rx).is_empty(), "{name} runs nothing");
    }
}

#[test]
fn keys_like_the_paste_keys_still_type() {
    let (mut app, _rx) = terminal();
    app.handle_key(KeyEvent::new(KeyCode::Char('V'), KeyModifiers::SHIFT));
    app.handle_key(KeyEvent::new(KeyCode::Insert, KeyModifiers::NONE));
    assert!(!app.take_paste_request());
    assert_eq!(app.input(), "V");
}

#[test]
fn a_right_click_anywhere_in_the_terminal_offers_paste() {
    let (mut app, _rx) = terminal();
    let output = cell_of(&mut app, "hi");
    let (column, prompt) = cell_of(&mut app, "$ ");
    // The output, a command above it and the blank rows under the prompt.
    for at in [output, (column + 4, prompt - 1), (column, prompt + 3)] {
        mouse_at(&mut app, MouseEventKind::Down(MouseButton::Right), at);
        assert!(app.context_menu().is_some(), "{at:?}: the text menu opened");
        let screen = render_rows(&mut app, 120).join("\n");
        assert!(screen.contains("Paste"), "{at:?}:\n{screen}");
        // Nothing is selected, so Paste is the first that applies.
        app.handle_key(KeyEvent::from(KeyCode::Enter));
        assert!(
            app.take_paste_request(),
            "{at:?}: Paste reads the clipboard"
        );
        assert!(app.context_menu().is_none());
    }
}

#[test]
fn the_chat_tab_menu_still_only_copies() {
    let mut app = app_with_model(None);
    app.set_clipboard_peek(|| Peek::Filled);
    submit_message(&mut app, "hello there");
    let at = cell_of(&mut app, "hello there");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Right), at);
    let menu = app.context_menu().expect("the text menu opened");
    // A message the user sent has its own menu, which copies too.
    assert!(
        matches!(menu.target, MenuTarget::Text(_) | MenuTarget::Sent { .. }),
        "{menu:?}"
    );
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(screen.contains("Copy"), "{screen}");
    assert!(!screen.contains("Paste"), "{screen}");
}

#[cfg(not(any(target_os = "macos", windows)))]
#[test]
fn a_middle_click_pastes_the_primary_selection_at_the_prompt() {
    let (mut app, mut rx) = terminal();
    type_text(&mut app, "echo ");
    let output = cell_of(&mut app, "hi");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Middle), output);
    assert!(
        app.take_primary_paste_request(),
        "it asks for the selection"
    );
    assert!(!app.take_paste_request(), "not the clipboard");
    app.paste_primary(Ok(Clipboard::Text("selected\ntext".to_string())));
    assert_eq!(app.input(), "echo selected\ntext");
    assert!(ran(&mut rx).is_empty());

    // On the prompt too; nothing selected pastes nothing, silently.
    let prompt = cell_of(&mut app, "$ echo");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Middle), prompt);
    assert!(app.take_primary_paste_request());
    app.paste_primary(Ok(Clipboard::Empty));
    assert_eq!(app.input(), "echo selected\ntext");
    assert!(app.notification().is_none(), "{:?}", app.notification());
}

#[test]
fn a_multi_line_paste_lands_whole_and_runs_only_on_enter() {
    let (mut app, mut rx) = terminal();
    app.paste_clipboard(Ok(Clipboard::Text("echo one\r\necho two\rlast".into())));
    assert_eq!(app.input(), "echo one\necho two\nlast");
    // A host terminal's bracketed paste arrives as one event.
    app.handle_paste("\nmore");
    assert_eq!(app.input(), "echo one\necho two\nlast\nmore");
    assert!(ran(&mut rx).is_empty(), "nothing runs until Enter");
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(ran(&mut rx), ["echo one\necho two\nlast\nmore"]);
}

#[test]
fn a_pasted_image_path_is_typed_at_the_terminal_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shot.png");
    std::fs::write(&path, PNG).unwrap();
    let path = path.to_string_lossy().into_owned();
    let (mut app, _rx) = terminal();
    type_text(&mut app, "file ");
    app.handle_paste(&path);
    assert_eq!(app.input(), format!("file {path}"));
    assert_eq!(app.attached_images(), 0, "nothing attached to a command");
}

#[test]
fn a_clipboard_image_is_refused_at_the_terminal_prompt() {
    let (mut app, _rx) = terminal();
    type_text(&mut app, "ls");
    app.paste_clipboard(Ok(Clipboard::Image(PNG.to_vec())));
    assert_eq!(app.input(), "ls");
    assert_eq!(app.attached_images(), 0);
    let (notice, _) = app.notification().expect("it says why");
    assert!(notice.contains("only text"), "{notice}");
}
