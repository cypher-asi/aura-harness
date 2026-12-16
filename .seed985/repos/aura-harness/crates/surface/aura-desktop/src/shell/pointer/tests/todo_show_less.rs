//! The chat's to-do drawer on the desktop: `+N more` expands it, `less`
//! in the same header cell (or Alt+L) collapses it back, and `+N more`
//! expands it again, with the native chat on or off.

use super::support::{cell_of, click_at, click_on, header_less, more_label};
use super::*;

/// A chat with eight open to-dos, the first in progress, the window
/// drawing the chat itself or not.
fn eight_todos(host_chat: bool) -> Stage {
    use aura_ui::events::{TodoState, TodoView};

    let todos = (0..8)
        .map(|i| TodoView {
            id: None,
            content: format!("Item {i} "),
            state: if i == 0 {
                TodoState::InProgress
            } else {
                TodoState::Pending
            },
            assignee: None,
            task: None,
            blocked_by: None,
            ready: false,
            proof: None,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.tabs.front_mut().tui.set_host_chat(host_chat);
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    stage
}

/// Whether the drawer lists every to-do, `+N more` having loaded them.
fn loaded(stage: &Stage) -> bool {
    cell_of(stage, "Item 7 ").is_some()
}

#[test]
fn less_in_the_more_cell_collapses_by_click_and_by_alt_l() {
    for host_chat in [true, false] {
        let mut stage = eight_todos(host_chat);
        let more = more_label(&stage).expect("+N more in the header");
        let more_at = cell_of(&stage, &more).expect("drawn");
        assert!(header_less(&stage).is_none(), "host chat {host_chat}");

        for round in 0..2 {
            click_on(&mut stage, &more);
            assert!(loaded(&stage), "+N more expands, round {round}");
            assert!(more_label(&stage).is_none());
            let less = header_less(&stage).expect("less in the header");
            // ` +N more ` and `  less   ` share their cell: `less` starts
            // a column past where `+N more` did.
            assert_eq!(less.x, more_at.x + 1, "host chat {host_chat}");

            click_at(&mut stage, less);
            assert!(!loaded(&stage), "less collapses, round {round}");
            assert_eq!(more_label(&stage), Some(more.clone()));
            assert!(header_less(&stage).is_none());
        }

        click_on(&mut stage, &more);
        assert!(header_less(&stage).is_some());
        stage.key(ModifiersState::ALT, Press::typing("l"));
        stage.draw();
        assert!(!loaded(&stage), "Alt+L collapses");
        assert_eq!(more_label(&stage).as_ref(), Some(&more));
    }
}
