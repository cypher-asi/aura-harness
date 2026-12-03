//! The chat's to-do drawer on the desktop: `+N more` expands it, `Show
//! less` (or Alt+L) collapses it back, and `+N more` expands it again.

use super::support::{cell_of, click_on, more_label};
use super::*;

/// A chat with eight open to-dos, the first in progress.
fn eight_todos() -> Stage {
    use aura_ui::events::{TodoState, TodoView};

    let todos = (0..8)
        .map(|i| TodoView {
            content: format!("Item {i} "),
            state: if i == 0 {
                TodoState::InProgress
            } else {
                TodoState::Pending
            },
            assignee: None,
            task: None,
            proof: None,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    stage
}

/// Whether the drawer lists the to-dos `+N more` loaded, `Show less`
/// under them.
fn loaded(stage: &Stage) -> bool {
    cell_of(stage, "Item 7 ").is_some() && cell_of(stage, "Show less").is_some()
}

#[test]
fn show_less_collapses_what_more_expanded_by_click_and_by_alt_l() {
    let mut stage = eight_todos();
    let more = more_label(&stage).expect("+N more in the header");
    assert!(cell_of(&stage, "Show less").is_none());

    click_on(&mut stage, &more);
    assert!(loaded(&stage), "+N more expands");
    assert!(more_label(&stage).is_none());

    click_on(&mut stage, "Show less");
    assert!(!loaded(&stage), "Show less collapses");
    assert_eq!(more_label(&stage), Some(more.clone()));
    assert!(cell_of(&stage, "Show less").is_none());

    click_on(&mut stage, &more);
    assert!(cell_of(&stage, "Show less").is_some());
    stage.key(ModifiersState::ALT, Press::typing("l"));
    stage.draw();
    assert!(!loaded(&stage), "Alt+L collapses");
    assert_eq!(more_label(&stage), Some(more));
}
