//! Paste in a member's TERMINAL tab: Ctrl+V, Ctrl+Shift+V, Shift+Insert
//! and Super+V, the text menu's Paste anywhere in the terminal and a
//! middle click all read through the window's reader (`shell/paste.rs`)
//! and land at the prompt, whole and not run.

use super::*;
use aura_ui_terminal::clipboard::{Clipboard, Selection};

const COPIED: &str = "echo one\necho two";
const SELECTED: &str = "selected";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

/// A clipboard holding [`COPIED`] and a primary selection [`SELECTED`].
#[allow(clippy::unnecessary_wraps)]
fn text_read(selection: Selection) -> std::io::Result<Clipboard> {
    let text = match selection {
        Selection::Clipboard => COPIED,
        Selection::Primary => SELECTED,
    };
    Ok(Clipboard::Text(text.to_string()))
}

/// A clipboard holding an image.
#[allow(clippy::unnecessary_wraps)]
fn image_read(_: Selection) -> std::io::Result<Clipboard> {
    Ok(Clipboard::Image(PNG.to_vec()))
}

/// The TERMINAL tab with `echo hi` run and its output shown, reading the
/// clipboard with `reader`.
fn terminal(reader: crate::shell::paste::Reader) -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.paste_reader = reader;
    // The menu peeks before it calls the reader. An empty desktop clipboard
    // must not disable Paste when the fake reader has text or an image.
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.set_clipboard_peek(|| aura_ui_terminal::ClipboardPeek::Filled);
    stage.type_text("$echo hi");
    stage.key(ModifiersState::empty(), Press::of(NamedKey::Enter));
    let finished = [
        UiCommand::CommandFinished {
            output: "hi\n".to_string(),
            exit_code: None,
        },
        UiCommand::Complete,
    ];
    stage
        .shell
        .commands(finished.map(|command| UiCommand::ForAgent {
            agent_id: "a1".into(),
            command: Box::new(command),
        }));
    stage.draw();
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), ChatTab::Terminal);
    assert!(ran(&mut stage).iter().any(|run| run.contains("echo hi")));
    stage
}

/// The commands asked to run since last asked.
fn ran(stage: &mut Stage) -> Vec<String> {
    let asked = stage.asked();
    asked
        .into_iter()
        .filter(|event| event.contains("RunCommand"))
        .collect()
}

fn input(stage: &Stage) -> String {
    stage.shell.tabs.front().tui.input().to_string()
}

/// A point in the terminal's panel, `down` of the way from its top.
fn in_terminal(stage: &Stage, down: f32) -> Point {
    let area = stage.chat().area;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let row = area.y + (f32::from(area.height) * down) as u16;
    support::cell_point(stage, area.x + area.width / 2, row)
}

#[test]
fn every_paste_key_pastes_at_the_terminal_prompt() {
    let ctrl = ModifiersState::CONTROL;
    let keys = [
        ("Ctrl+V", ctrl, Press::typing("v")),
        (
            "Ctrl+Shift+V",
            ctrl | ModifiersState::SHIFT,
            Press::chord("v", "V", "V"),
        ),
        (
            "Shift+Insert",
            ModifiersState::SHIFT,
            Press::of(NamedKey::Insert),
        ),
        ("Super+V", ModifiersState::SUPER, Press::typing("v")),
    ];
    for (name, held, press) in keys {
        let mut stage = terminal(text_read);
        stage.key(held, press);
        stage.draw();
        assert_eq!(input(&stage), COPIED, "{name}: the lines arrive whole");
        assert!(ran(&mut stage).is_empty(), "{name}: nothing runs");
    }
}

#[test]
fn a_pasted_command_runs_on_enter_as_typed() {
    let mut stage = terminal(text_read);
    stage.key(ModifiersState::CONTROL, Press::typing("v"));
    stage.draw();
    stage.key(ModifiersState::empty(), Press::of(NamedKey::Enter));
    let ran = ran(&mut stage);
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(ran[0].contains("echo one\\necho two"), "{ran:?}");
}

#[test]
fn the_text_menu_pastes_anywhere_in_the_terminal() {
    for down in [0.1, 0.5, 0.9] {
        let mut stage = terminal(text_read);
        let at = in_terminal(&stage, down);
        stage.shell.pointer_moved(at);
        stage.shell.button(MouseButton::Right, true, stage.now);
        stage.shell.button(MouseButton::Right, false, stage.now);
        stage.draw();
        let paste = support::cell_of(&stage, "Paste");
        let paste = paste.unwrap_or_else(|| panic!("{down}: {}", stage.shell.text()));
        support::click_at(&mut stage, paste);
        stage.draw();
        assert_eq!(input(&stage), COPIED, "{down}");
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
#[test]
fn a_middle_click_pastes_the_primary_selection() {
    let mut stage = terminal(text_read);
    stage.type_text("echo ");
    let at = in_terminal(&stage, 0.5);
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Middle, true, stage.now);
    stage.shell.button(MouseButton::Middle, false, stage.now);
    stage.draw();
    assert_eq!(input(&stage), format!("echo {SELECTED}"));
    assert!(ran(&mut stage).is_empty());
}

#[test]
fn a_clipboard_image_attaches_nothing_to_a_command() {
    let mut stage = terminal(image_read);
    stage.type_text("ls");
    stage.key(ModifiersState::CONTROL, Press::typing("v"));
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.input(), "ls");
    assert_eq!(tui.attached_images(), 0);
    let (notice, _) = tui.notification().expect("it says why");
    assert!(notice.contains("only text"), "{notice}");
}
