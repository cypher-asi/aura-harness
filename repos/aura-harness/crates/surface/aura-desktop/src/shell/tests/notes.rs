//! Notes in the window.

use super::*;
use aura_core_notes::{FileBody, FileMeta, NotePath, NoteRef, RootId};
use aura_ui::events::{MessageData, MessageRole, NotesUpdate, OpenedNoteView, RootView};
use aura_ui_terminal::ShellApp;

fn root() -> RootId {
    RootId::new("notes").unwrap()
}

fn plan() -> NoteRef {
    NoteRef::new(root(), NotePath::new("Plan.md").unwrap())
}

fn opened(text: &str) -> NotesUpdate {
    NotesUpdate::Opened(Box::new(OpenedNoteView {
        note: plan(),
        meta: FileMeta::of(NotePath::new("Plan.md").unwrap(), text.as_bytes(), true),
        body: FileBody::Text { text: text.into() },
        edit_switch: false,
        chats: vec!["s1".into()],
        archived_chats: Vec::new(),
    }))
}

#[test]
fn explore() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.tabs.front_mut().tui.switch_shell_app(ShellApp::Notes);
    stage.shell.commands([
        UiCommand::Notes(NotesUpdate::SetRoots(vec![RootView {
            id: root(),
            name: "My notes".into(),
            dir: "/n".into(),
        }])),
        UiCommand::Notes(opened("# Plan\n\n- [ ] call ana\n")),
    ]);
    stage.shell.frame(stage.now);
    println!("{}", stage.shell.shown_text());
    stage.shell.modifiers = winit::keyboard::ModifiersState::CONTROL;
    stage
        .shell
        .key_pressed(&super::super::keys::Press::chord("k", "k", "k"), stage.now);
    stage.shell.modifiers = winit::keyboard::ModifiersState::empty();
    println!("{:?}", stage.asked());
    stage.shell.commands([
        UiCommand::SetAgents(vec![
            agent("a1", "agent01", false),
            agent("s1", "sidekick", false),
        ]),
        UiCommand::SetActiveAgent("s1".into()),
        UiCommand::ShowMessage(MessageData::new(MessageRole::User, "tidy it")),
        UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, "Done, I tidied it.")),
    ]);
    stage.shell.frame(stage.now);
    stage.shell.frame(stage.now);
    println!("{}", stage.shell.shown_text());
    let tui = &stage.shell.tabs.front().tui;
    println!("view {:?}", tui.chat_view().map(|v| v.body));
    println!("input {:?}", tui.hosted_input().map(|i| i.text));
    println!("wants ime {}", stage.shell.wants_ime());
}
