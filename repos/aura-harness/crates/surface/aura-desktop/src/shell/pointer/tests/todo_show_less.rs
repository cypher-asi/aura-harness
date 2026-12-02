//! The chat's to-do drawer on the desktop: `+N more` expands it, `Show
//! less` (or Alt+L) collapses it back, and `+N more` expands it again,
//! with the conversation on the grid or painted natively.

use super::support::cell_point;
use super::*;

/// A chat with eight open to-dos, the first in progress, with the
/// conversation painted natively when `native`.
fn eight_todos(native: bool) -> Stage {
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
    stage.shell.tabs.front_mut().tui.set_host_chat(native);
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    stage
}

/// The cell where `needle` starts on screen, if it is drawn.
fn cell_of(stage: &Stage, needle: &str) -> Option<Position> {
    (0..stage.shell.rows).find_map(|row| {
        let cells = stage.shell.shown_row(row);
        let mut text = String::new();
        let mut starts = Vec::new();
        for cell in cells.iter() {
            starts.push(text.len());
            text.push_str(cell.symbol());
        }
        let at = text.find(needle)?;
        let col = starts.partition_point(|&start| start < at);
        Some(Position::new(u16::try_from(col).unwrap(), row))
    })
}

/// The header's `+N more`, as it reads.
fn more_label(stage: &Stage) -> Option<String> {
    let text = stage.shell.text();
    text.lines().find_map(|line| {
        let start = line.find('+')?;
        let rest = &line[start + 1..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        (digits > 0 && rest[digits..].starts_with(" more"))
            .then(|| format!("+{} more", &rest[..digits]))
    })
}

/// A left click on the cell where `needle` starts.
fn click_on(stage: &mut Stage, needle: &str) {
    let at = cell_of(stage, needle).unwrap_or_else(|| panic!("{needle} is drawn"));
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

/// Whether the drawer lists the to-dos `+N more` loaded, `Show less`
/// under them.
fn loaded(stage: &Stage) -> bool {
    cell_of(stage, "Item 7 ").is_some() && cell_of(stage, "Show less").is_some()
}

#[test]
fn show_less_collapses_what_more_expanded_by_click_and_by_alt_l() {
    for native in [false, true] {
        let mut stage = eight_todos(native);
        let more = more_label(&stage).expect("+N more in the header");
        assert!(cell_of(&stage, "Show less").is_none(), "native {native}");

        click_on(&mut stage, &more);
        assert!(loaded(&stage), "native {native}: +N more expands");
        assert!(more_label(&stage).is_none(), "native {native}");

        click_on(&mut stage, "Show less");
        assert!(!loaded(&stage), "native {native}: Show less collapses");
        assert_eq!(more_label(&stage), Some(more.clone()), "native {native}");
        assert!(cell_of(&stage, "Show less").is_none(), "native {native}");

        click_on(&mut stage, &more);
        assert!(cell_of(&stage, "Show less").is_some(), "native {native}");
        stage.key(ModifiersState::ALT, Press::typing("l"));
        stage.draw();
        assert!(!loaded(&stage), "native {native}: Alt+L collapses");
        assert_eq!(more_label(&stage), Some(more), "native {native}");
    }
}
