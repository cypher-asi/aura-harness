//! Notes' polish in the window: the selection toolbar takes a click, and
//! a note dragged onto a folder in the list moves there.

use super::support::{cell_of, cell_point, click_on};
use super::*;
use crate::shell::tests::notes::editing;
use aura_core_notes::listing::TreeEntry;
use aura_core_notes::{NotePath, RootId};
use aura_ui::events::NotesUpdate;

fn shift_right(stage: &mut Stage, times: usize) {
    stage.shell.modifiers = ModifiersState::SHIFT;
    for _ in 0..times {
        stage
            .shell
            .key_pressed(&Press::of(NamedKey::ArrowRight), stage.now);
    }
    stage.shell.modifiers = ModifiersState::empty();
}

#[test]
fn a_click_on_the_toolbars_b_bolds_the_selection() {
    let mut stage = editing("call ana");
    // From the note's start: Home, then select four chars.
    stage.shell.modifiers = ModifiersState::CONTROL;
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Home), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    shift_right(&mut stage, 4);
    stage.draw();
    assert!(
        stage.shell.text().contains(" B  I  U  </>  Copy  Ask "),
        "{}",
        stage.shell.text()
    );
    stage.asked();
    click_on(&mut stage, " B ");
    let asked = stage.asked();
    assert!(
        asked
            .iter()
            .any(|e| e.starts_with("Notes(Edited") && e.contains("insert: \"**\"")),
        "{asked:?}"
    );
    assert!(stage.shell.text().contains("call"), "the text stays");
}

#[test]
fn a_note_dragged_onto_a_folder_moves_there() {
    let mut stage = editing("text");
    let root = RootId::new("notes").expect("a root");
    let entry = |path: &str, folder: bool| {
        let path = NotePath::new(path).expect("a path");
        TreeEntry {
            kind: (!folder).then(|| aura_core_notes::FileKind::detect(&path, b"")),
            path,
            folder,
            modified_ms: 0,
            byte_len: 0,
        }
    };
    stage.shell.commands([UiCommand::Notes(NotesUpdate::Folder {
        root,
        folder: None,
        entries: vec![entry("work", true), entry("Plan.md", false)],
    })]);
    stage.draw();
    let from = cell_of(&stage, "Plan").expect("the note is listed");
    let to = cell_of(&stage, "work").expect("the folder is listed");
    stage.asked();
    stage
        .shell
        .pointer_moved(cell_point(&stage, from.x + 1, from.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage
        .shell
        .pointer_moved(cell_point(&stage, to.x + 1, to.y));
    stage.draw();
    assert!(
        stage.shell.text().contains("move here"),
        "the folder is lit"
    );
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let asked = stage.asked();
    let moved = asked
        .iter()
        .find(|e| e.starts_with("Notes(Move"))
        .unwrap_or_else(|| panic!("a move was asked: {asked:?}"));
    assert!(
        moved.contains("Plan.md") && moved.contains("work"),
        "{moved}"
    );
}
