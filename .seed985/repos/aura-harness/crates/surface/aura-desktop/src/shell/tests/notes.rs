//! Notes in the window: typing into the note's editor and its search row
//! through an input method.

use super::super::keys::Press;
use super::*;
use crate::geom::Point;
use aura_core_notes::{FileBody, FileMeta, NotePath, NoteRef, RootId};
use aura_ui::events::{NotesUpdate, OpenedNoteView, RootView};
use aura_ui_terminal::ShellApp;
use winit::keyboard::{ModifiersState, NamedKey};

fn root() -> RootId {
    RootId::new("notes").expect("a root id")
}

fn plan() -> NoteRef {
    NoteRef::new(root(), NotePath::new("Plan.md").expect("a path"))
}

fn opened(text: &str) -> NotesUpdate {
    let path = NotePath::new("Plan.md").expect("a path");
    NotesUpdate::Opened(Box::new(OpenedNoteView {
        note: plan(),
        meta: FileMeta::of(path, text.as_bytes(), true),
        body: FileBody::Text { text: text.into() },
        edit_switch: false,
        chats: Vec::new(),
        archived_chats: Vec::new(),
    }))
}

/// Notes in front with `Plan.md` holding `text` open, the keys in the
/// note at its end.
pub(crate) fn editing(text: &str) -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.switch_shell_app(ShellApp::Notes);
    stage.shell.commands([
        UiCommand::Notes(NotesUpdate::SetRoots(vec![RootView {
            id: root(),
            name: "My notes".into(),
            dir: "/n".into(),
        }])),
        UiCommand::Notes(opened(text)),
    ]);
    stage.shell.frame(stage.now);
    // Tab goes from the list to the note, Ctrl+End to its end.
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Tab), stage.now);
    stage.shell.modifiers = ModifiersState::CONTROL;
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::End), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    stage.shell.frame(stage.now);
    stage.asked();
    stage
}

/// What the window typed into the note since last asked: the edits'
/// inserted text, in order.
fn typed(stage: &mut Stage) -> String {
    stage
        .asked()
        .iter()
        .filter(|event| event.starts_with("Notes(Edited"))
        .flat_map(|event| {
            event
                .split("insert: \"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The window's row holding the note's caret.
fn caret_row(stage: &Stage) -> String {
    let caret = stage.shell.tabs.front().tui.text_caret().expect("a caret");
    stage
        .shell
        .text()
        .lines()
        .nth(usize::from(caret.y))
        .unwrap_or_default()
        .to_owned()
}

fn typed_from_window(stage: &mut Stage, text: &str) {
    let mut buffer = [0; 4];
    for c in text.chars() {
        let press = Press::typing(c.encode_utf8(&mut buffer));
        stage.shell.key_from_window(&press, stage.now);
    }
}

#[test]
fn the_note_takes_an_input_method_with_its_window_under_the_caret() {
    let mut stage = editing("call ana");
    assert!(stage.shell.wants_ime(), "the note takes composed text");
    let (at, size) = stage.shell.ime_area().expect("an area");
    let caret = stage.shell.tabs.front().tui.text_caret().expect("a caret");
    // Its middle is on the caret's cell, the grid being under the bar.
    let shell = &stage.shell;
    let bar = crate::tab_bar::height(&shell.metrics);
    let middle = Point::new(at.x + size.width / 2.0, at.y - bar + size.height / 2.0);
    let found = (shell.metrics).cell_at(shell.grid_area(), shell.cols, shell.rows, middle);
    assert_eq!((found.x, found.y), (caret.x, caret.y));
    assert_eq!(size.height, shell.metrics.cell.height);
    // Back in the list, nothing takes text: no input method.
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Escape), stage.now);
    stage.shell.frame(stage.now);
    assert!(!stage.shell.wants_ime());
}

#[test]
fn composed_text_shows_in_the_note_and_is_typed_once_committed() {
    let mut stage = editing("");
    stage.shell.ime_preedit("\u{306b}\u{307b}".into(), Some(3));
    stage.shell.frame(stage.now);
    assert!(
        caret_row(&stage).contains('\u{306b}'),
        "{}",
        caret_row(&stage)
    );
    // Keys while composing are the input method's.
    typed_from_window(&mut stage, "n");
    assert_eq!(typed(&mut stage), "", "nothing typed yet");
    stage.shell.ime_preedit(String::new(), None);
    stage.shell.ime_commit("\u{65e5}\u{672c}", stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(typed(&mut stage), "\u{65e5}\u{672c}");
    let row = caret_row(&stage);
    assert!(
        row.contains('\u{65e5}') && !row.contains('\u{306b}'),
        "{row}"
    );
}

#[test]
fn a_dead_key_composes_its_accent_then_types_the_letter() {
    let mut stage = editing("caf");
    // A dead key: the accent shows alone, composed, until the letter.
    stage.shell.ime_preedit("\u{b4}".into(), Some(2));
    stage.shell.frame(stage.now);
    assert!(caret_row(&stage).contains("caf\u{b4}"));
    stage.shell.ime_preedit(String::new(), None);
    stage.shell.ime_commit("\u{e9}", stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(typed(&mut stage), "\u{e9}");
    assert!(caret_row(&stage).contains("caf\u{e9}"));
}

#[test]
fn a_commit_of_what_a_key_just_typed_is_not_typed_again() {
    let mut stage = editing("");
    typed_from_window(&mut stage, "a");
    stage.shell.ime_commit("a", stage.now);
    assert_eq!(typed(&mut stage), "a");
}

#[test]
fn an_unanswered_escape_ends_the_composition_in_the_note() {
    let mut stage = editing("x");
    stage.shell.ime_preedit("\u{306b}".into(), None);
    stage.shell.frame(stage.now);
    stage.shell.ime_escape_heard(stage.now);
    stage.pass(super::super::ime::CANCEL_GRACE * 2);
    stage.shell.frame(stage.now);
    assert!(!caret_row(&stage).contains('\u{306b}'));
    assert!(
        stage.shell.take_ime_restart(),
        "the input method starts afresh"
    );
    assert_eq!(typed(&mut stage), "");
}

#[test]
fn the_search_row_takes_composed_text() {
    let mut stage = editing("");
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Escape), stage.now);
    stage.shell.key_pressed(&Press::typing("/"), stage.now);
    stage.shell.frame(stage.now);
    assert!(stage.shell.wants_ime());
    stage.shell.ime_preedit("\u{306b}".into(), None);
    stage.shell.frame(stage.now);
    // A wide char's second cell reads as a blank.
    assert!(caret_row(&stage).contains("\u{306b} \u{258f}"));
    stage.shell.ime_preedit(String::new(), None);
    stage.shell.ime_commit("\u{65e5}", stage.now);
    stage.shell.frame(stage.now);
    assert!(caret_row(&stage).contains("\u{65e5} \u{258f}"));
}
