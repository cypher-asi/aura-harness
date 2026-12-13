//! A right click on a to-do of the drawer or a queued message on the
//! desktop opens its menu, Edit and Delete, as in the terminal: Delete
//! removes a to-do immediately but asks for `y` before removing a queued
//! message. Edit opens EDIT TO-DO or puts the message back in the input.

use super::queue_menu::click_over_lists;
use super::support::{cell_of, cell_point};
use super::*;
use aura_ui::events::{QueuedItemView, TodoState, TodoView};

fn docked() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([
        UiCommand::SetTodos(vec![TodoView {
            id: Some("1".into()),
            content: "Review the parser".into(),
            state: TodoState::Pending,
            assignee: None,
            task: None,
            proof: None,
            blocked_by: None,
            ready: false,
        }]),
        UiCommand::SetQueue(vec![QueuedItemView {
            id: 4,
            text: "Queued words".into(),
            editable: true,
            urgent: false,
        }]),
    ]);
    stage.draw();
    stage
}

fn right_click_on(stage: &mut Stage, needle: &str) {
    let at = cell_of(stage, needle).unwrap_or_else(|| panic!("{needle} drawn"));
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

#[test]
fn a_right_click_on_a_todo_or_a_queued_message_offers_edit_and_delete() {
    for needle in ["Review the parser", "Queued words"] {
        let mut stage = docked();
        right_click_on(&mut stage, needle);
        let text = stage.shell.text();
        assert!(cell_of(&stage, " Edit ").is_some(), "{needle}: {text}");
        assert!(cell_of(&stage, " Delete ").is_some(), "{needle}: {text}");
    }
}

/// Right click on `needle` and pick `item` of its menu.
fn pick(stage: &mut Stage, needle: &str, item: &str) {
    right_click_on(stage, needle);
    let at = cell_of(stage, item).unwrap_or_else(|| panic!("{item} drawn"));
    click_over_lists(stage, Position::new(at.x + 1, at.y));
}

#[test]
fn delete_only_asks_for_y_for_the_queued_message() {
    for (needle, sent, confirm) in [
        ("Review the parser", "EditTodo", false),
        ("Queued words", "RemoveQueued", true),
    ] {
        let mut stage = docked();
        stage.asked();
        pick(&mut stage, needle, " Delete ");
        if confirm {
            assert!(stage.asked().is_empty(), "{needle}: nothing before y");
            stage.type_text("y");
        }
        stage.draw();
        let asked = stage.asked();
        assert!(asked.iter().any(|event| event.contains(sent)), "{asked:?}");
        assert!(cell_of(&stage, needle).is_none(), "{needle} left");
    }
}

#[test]
fn edit_rewords_the_todo_and_puts_the_message_in_the_input() {
    let mut stage = docked();
    stage.asked();
    pick(&mut stage, "Review the parser", " Edit ");
    assert!(
        cell_of(&stage, "EDIT TO-DO").is_some(),
        "{}",
        stage.shell.text()
    );
    stage.type_text(" again");
    stage.key(ModifiersState::CONTROL, Press::of(NamedKey::Enter));
    stage.draw();
    let asked = stage.asked();
    assert!(
        asked
            .iter()
            .any(|event| event.contains("Review the parser again")),
        "{asked:?}"
    );

    pick(&mut stage, "Queued words", " Edit ");
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.editing_queued());
    assert_eq!(tui.input(), "Queued words");
}
