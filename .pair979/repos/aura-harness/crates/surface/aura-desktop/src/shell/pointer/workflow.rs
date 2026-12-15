//! A node of the open workflow's canvas, held by the left button, follows
//! the pointer by the pixel rather than the cell: the window hands the
//! terminal UI the pointer in fractions of a grid cell
//! (`App::drag_workflow_node`) on every move and once right after the
//! press, and draws a frame for each.

use super::super::Shell;
use crate::geom::Point;
use crossterm::event::{MouseButton as Button, MouseEventKind};
use std::time::Instant;

impl Shell {
    /// The pointer moved to `in_grid` with the left button down: a held
    /// node follows it, and a frame is asked for.
    pub(super) fn drag_workflow_node(&mut self, in_grid: Point, started: Instant) {
        if self.pointer.left_down && self.send_workflow_drag(in_grid) {
            self.settle(started);
        }
    }

    /// After `kind` went to the terminal UI: a left press that took hold
    /// of a node holds it where the pointer is, to the pixel, so it does
    /// not jump on the first move.
    pub(super) fn hold_workflow_node(&mut self, kind: MouseEventKind) {
        if kind != MouseEventKind::Down(Button::Left) {
            return;
        }
        if let Some(at) = self.pointer.on_grid {
            self.send_workflow_drag(at);
        }
    }

    /// Hand the terminal UI the pointer at `in_grid` in grid cells, to
    /// a node it holds. Returns whether one was held.
    fn send_workflow_drag(&mut self, in_grid: Point) -> bool {
        let origin = self.metrics.origin(self.grid_area(), self.cols);
        let cell = self.metrics.cell;
        let at = (
            (in_grid.x - origin.x) / cell.width,
            (in_grid.y - origin.y) / cell.height,
        );
        if !(at.0.is_finite() && at.1.is_finite()) {
            return false;
        }
        self.tabs.front_mut().tui.drag_workflow_node(at)
    }
}
