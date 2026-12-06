//! A workflow's node dragged through the window follows the pointer by
//! the pixel, not the cell: a move of a few pixels inside one grid cell
//! moves the card and asks for a frame.

use super::workflow_menus::{cell_point, workflow_stage_with};
use super::*;
use aura_ui_terminal::canvas::Gesture;

/// Where the held node's corner is drawn, in canvas cells.
fn held(stage: &Stage) -> Option<(f32, f32)> {
    let tui = &stage.shell.tabs.front().tui;
    match tui.hosted_workflow()?.editor.gesture() {
        Some(&Gesture::Move { pos, .. }) => Some(pos),
        _ => None,
    }
}

#[test]
fn a_held_node_moves_with_the_pointer_inside_one_cell() {
    let mut stage = workflow_stage_with(true);
    // The reviewer at (40, 2), grabbed at cell (45, 3).
    let grab = cell_point(&stage, (45, 3));
    stage.shell.pointer_moved(grab);
    stage.shell.button(MouseButton::Left, true, stage.now);
    assert_eq!(held(&stage), Some((40.0, 2.0)), "held, not yet moved");
    stage.shell.dirty = false;
    // A third of a cell right, still inside the cell pressed.
    let cell = stage.shell.metrics.cell;
    stage
        .shell
        .pointer_moved(Point::new(grab.x + cell.width / 3.0, grab.y));
    assert!(stage.shell.dirty, "a frame is asked for");
    let (x, y) = held(&stage).expect("still held");
    assert!((x - (40.0 + 1.0 / 3.0)).abs() < 0.01, "{x}");
    assert!((y - 2.0).abs() < 0.01, "{y}");
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let graph = tui.hosted_workflow().expect("drawn").editor.graph();
    let review = graph.node("review").map(|n| n.at);
    assert_eq!(review, Some((40, 2)), "a third of a cell drops back");
}
