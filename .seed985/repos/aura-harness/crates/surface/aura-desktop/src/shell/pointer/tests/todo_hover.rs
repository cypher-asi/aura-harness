//! Hovering the TO-DO drawer's items asks for a frame each time what is
//! lit changes, and only then: the window draws nothing it is not asked
//! for, so a move that lit an item but asked for no frame showed its
//! highlight only when something else did, behind the pointer.

use super::support::{cell_of, cell_point};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;

/// Move the pointer to cell `(col, row)` from a window with nothing to
/// draw, and tell whether it asked for a frame.
fn asks_for_a_frame(stage: &mut Stage, (col, row): (u16, u16)) -> bool {
    stage.draw();
    stage.shell.dirty = false;
    stage.shell.pointer_moved(cell_point(stage, col, row));
    stage.shell.dirty()
}

/// `Chore 0 ` is given to a member and lights under the pointer;
/// `Chore 1 ` is given to no one and does not, so a move between them
/// changes only which item is lit.
#[test]
fn a_move_asks_for_a_frame_only_when_the_lit_item_changes() {
    let mut stage = channel_with_todos();
    let lit = cell_of(&stage, "Chore 0 ").expect("the member's item is drawn");
    let plain = cell_of(&stage, "Chore 1 ").expect("an item of no one is drawn");

    asks_for_a_frame(&mut stage, (plain.x, plain.y));
    assert!(
        asks_for_a_frame(&mut stage, (lit.x, lit.y)),
        "onto the item it lights"
    );
    assert!(
        !asks_for_a_frame(&mut stage, (lit.x + 1, lit.y)),
        "along the item lit"
    );
    assert!(
        asks_for_a_frame(&mut stage, (plain.x, plain.y)),
        "off it, onto an item that does not light"
    );
}
