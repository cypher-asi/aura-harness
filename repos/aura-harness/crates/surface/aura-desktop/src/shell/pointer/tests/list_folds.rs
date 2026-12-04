//! A long list in a side panel folds a row at a time, while the panel's
//! side borders and the scrollbar on one stay whole and where they are.

use super::support::{cell_point, row_of};
use super::*;
use crate::geom::Rectangle;
use crate::scene::{Fill, Quad};
use crate::shapes::{self, Side};
use aura_ui::events::AgentSummary;
use ratatui::layout::Rect;
use std::ops::Range;

/// Forty agents in the projects list, every sixth one over the five after
/// it, so the list scrolls; the pointer is on the first one's chevron.
fn long_projects() -> (Stage, Position) {
    let agents = (0..40)
        .map(|n| AgentSummary {
            id: format!("a{n}"),
            name: format!("Agent a{n}"),
            zns_id: format!("0://terminal/a{n}"),
            depth: usize::from(n % 6 != 0),
            ..AgentSummary::default()
        })
        .collect();
    let mut stage = stage();
    stage.shell.commands([
        UiCommand::SetAgents(agents),
        UiCommand::SetActiveAgent("a0".to_string()),
    ]);
    stage.draw();
    let row = row_of(&stage, "Agent a0");
    let cells = stage.shell.shown_row(row);
    let col = cells
        .iter()
        .position(|cell| cell.symbol() == aura_ui::icon::Icon::FoldOpen.hosted());
    let chevron = Position::new(u16::try_from(col.expect("a0 is open")).unwrap(), row);
    stage
        .shell
        .pointer_moved(cell_point(&stage, chevron.x, chevron.y));
    stage.draw();
    (stage, chevron)
}

/// The panel drawn around `at`, in grid cells.
fn panel_at(stage: &Stage, at: Position) -> Rect {
    let tui = &stage.shell.tabs.front().tui;
    let panel = tui.pane_chrome().iter().find(|c| c.area.contains(at));
    panel.expect("a panel is drawn there").area
}

/// The pixel columns of the line, light or heavy, drawn down the middle
/// of grid column `col`.
#[allow(clippy::cast_possible_truncation)]
fn line_down(stage: &Stage, col: u16) -> Range<i32> {
    let metrics = stage.shell.metrics;
    let origin = metrics.origin(stage.shell.grid_area(), stage.shell.cols);
    let at = Point::new(origin.x + f32::from(col) * metrics.cell.width, 0.0);
    let cell = Rectangle::new(at, metrics.cell);
    let span = |c| shapes::upright_line(c, cell, Side::Left).expect("a line");
    let ((x0, x1), (heavy0, heavy1)) = (span('│'), span('┃'));
    x0.min(heavy0) as i32..x1.max(heavy1) as i32
}

/// The upright strokes painted down the line in `line`, top to bottom.
fn strokes(stage: &Stage, line: &Range<i32>) -> Vec<Quad> {
    let scene = stage.shell.painter.scene();
    let mut strokes: Vec<Quad> = (scene.quads.iter())
        .filter(|quad| quad.fill == Fill::Solid && quad.h > quad.w)
        .filter(|quad| line.start <= quad.x && quad.x.saturating_add_unsigned(quad.w) <= line.end)
        .copied()
        .collect();
    strokes.sort_by_key(|quad| (quad.y, quad.x));
    strokes
}

#[test]
fn a_long_list_folding_leaves_the_panels_side_borders_whole() {
    let (mut stage, chevron) = long_projects();
    let panel = panel_at(&stage, chevron);
    let left = line_down(&stage, panel.x);
    let right = line_down(&stage, panel.right() - 1);
    for fold in ["shutting", "opening"] {
        let border = strokes(&stage, &left);
        stage.shell.button(MouseButton::Left, true, stage.now);
        stage.shell.button(MouseButton::Left, false, stage.now);
        stage.draw();
        let scrollbar = strokes(&stage, &right);
        for ms in [25, 50, 75, 100] {
            stage.now += Duration::from_millis(25);
            stage.draw();
            assert_eq!(
                strokes(&stage, &left),
                border,
                "{fold}: the left border {ms} ms in"
            );
            assert_eq!(
                strokes(&stage, &right),
                scrollbar,
                "{fold}: the right one {ms} ms in"
            );
        }
        stage.now += Duration::from_millis(200);
        stage.draw();
        assert_eq!(
            strokes(&stage, &right),
            scrollbar,
            "{fold}: the list's own scrollbar"
        );
    }
}
