//! On the desktop, a selection in the lists docked under the chat follows
//! their entries as they scroll: held below the to-do drawer it scrolls
//! the drawer and copies what came into view. In the queued messages a
//! drag from one entry's text onto another selects and copies, and moves
//! nothing.

use super::support::{cell_of, cell_point};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use crate::shell::Effect;
use aura_ui::events::QueuedItemView;

/// The text the window was asked to copy since the last call.
fn copied(stage: &mut Stage) -> Vec<String> {
    (stage.shell.take_effects().into_iter())
        .filter_map(|effect| match effect {
            Effect::Copy(text) => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn a_selection_held_below_the_todo_drawer_scrolls_it_and_copies_it() {
    let mut stage = channel_with_todos();
    let start = cell_of(&stage, "Chore 0 ").expect("the item is drawn");
    stage.shell.take_effects();
    stage
        .shell
        .pointer_moved(cell_point(&stage, start.x, start.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.draw();

    let below = cell_point(&stage, start.x, stage.shell.rows - 2);
    stage.shell.pointer_moved(below);
    assert!(
        stage.shell.tabs.front().tui.selection_scrolling(),
        "held below the drawer's rows"
    );
    stage.pass(Duration::from_millis(100));
    stage.draw();
    assert!(
        cell_of(&stage, "Chore 0 ").is_none(),
        "the drawer scrolled its first item away"
    );
    assert!(stage.shell.tabs.front().tui.selection().is_some());

    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let copied = copied(&mut stage);
    let [text] = copied.as_slice() else {
        panic!("one copy: {copied:?}");
    };
    assert!(text.starts_with("Chore 0"), "{text:?}");
    assert!(text.contains("Chore 1"), "{text:?}");
    assert!(!stage.shell.tabs.front().tui.selection_scrolling());
}

#[test]
fn a_drag_from_one_queued_entrys_text_onto_another_moves_nothing() {
    let entry = |id: u64, text: &str| QueuedItemView {
        id,
        text: text.into(),
        editable: true,
        urgent: false,
    };
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetQueue(vec![
        entry(1, "Alpha message"),
        entry(2, "Bravo message"),
        entry(3, "Charlie message"),
    ])]);
    stage.draw();
    stage.asked();
    stage.shell.take_effects();
    let from = cell_of(&stage, "Charlie").expect("drawn");
    let onto = cell_of(&stage, "Alpha").expect("drawn");

    stage
        .shell
        .pointer_moved(cell_point(&stage, from.x + 3, from.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage
        .shell
        .pointer_moved(cell_point(&stage, onto.x, onto.y));
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();

    let asked = stage.asked();
    assert!(
        !asked.iter().any(|event| event.contains("MoveQueued")),
        "{asked:?}"
    );
    let alpha = cell_of(&stage, "Alpha").expect("drawn");
    let charlie = cell_of(&stage, "Charlie").expect("drawn");
    assert!(alpha.y < charlie.y, "the order is as it was");
    let copied = copied(&mut stage);
    let [text] = copied.as_slice() else {
        panic!("one copy: {copied:?}");
    };
    assert!(text.starts_with("Alpha message"), "{text:?}");
    assert!(text.contains("Bravo message"), "{text:?}");
    assert!(text.ends_with("Char"), "{text:?}");
}
