//! A drag over a to-do drawer row on the desktop selects its text and
//! copies it, the cells lit in the selection's colors, and opens nothing;
//! a click on the row still opens its member (`todo_rows_open_agent`).

use super::support::{cell_of, cell_point};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use crate::shell::Effect;
use ratatui::style::Modifier;

#[test]
fn a_drag_over_a_todo_row_copies_its_text_and_opens_no_member() {
    let mut stage = channel_with_todos();
    let start = cell_of(&stage, "Chore 0 ").expect("the item is drawn");
    let end = Position::new(start.x + 6, start.y);
    stage.shell.take_effects();

    stage
        .shell
        .pointer_moved(cell_point(&stage, start.x, start.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(cell_point(&stage, end.x, end.y));
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();

    let copied: Vec<Effect> = (stage.shell.take_effects().into_iter())
        .filter(|effect| matches!(effect, Effect::Copy(_)))
        .collect();
    assert_eq!(copied, [Effect::Copy("Chore 0".to_string())]);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.active_agent_id(), "a1", "the drag opened no member");
    let row = stage.shell.shown_row(start.y);
    for x in start.x..=end.x {
        let cell = &row[usize::from(x)];
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
    }
}
