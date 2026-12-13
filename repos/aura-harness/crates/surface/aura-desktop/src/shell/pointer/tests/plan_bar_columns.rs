//! The plan bar over the to-do drawer, painted: its dot is centred where
//! the drawer's dots and chevrons are, its title and its `plan · …` row
//! start in the columns of an item's text and detail, and under the
//! pointer its fill runs from one side border line to the other and from
//! under the chat's line's row (the list under the chat keeps that gap)
//! to the stroke below, at every window width.

use super::drawer_columns::{borders_beside, icon_cell, icon_centre, Shot};
use super::support::{cell_of, cell_point};
use super::*;
use crate::geom::Size;
use aura_ui::events::{PlanView, TodoProof, TodoState, TodoView};

/// Pixels the centres may differ by: an icon and a glyph land on whole
/// pixels each.
const SLACK: f32 = 1.0;

/// The window sizes the bar is checked at: the default and a narrower one.
const WINDOWS: [(f32, f32); 2] = [(1320.0, 860.0), (1000.0, 760.0)];

/// Pixels kept off each stroke's middle when looking for the fill, so a
/// stroke's own width is not taken for a gap.
const STROKE: f32 = 3.0;

/// A chat whose agent builds a plan, with a to-do under way, one waiting
/// and one done, in a window `size` big. The stage's clock is made up and
/// the loading waits are held, so every frame is the same.
fn planned((width, height): (f32, f32)) -> Stage {
    let todo = |content: &str, state: TodoState| TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: None,
        task: None,
        blocked_by: None,
        ready: false,
        proof: (state == TodoState::Completed).then(|| TodoProof::Reported {
            pushed: Some(Vec::new()),
        }),
    };
    let mut stage = stage();
    stage.seed(false);
    stage.shell.resized(Size::new(width, height), 1.0);
    stage.shell.commands([
        UiCommand::SetTodos(vec![
            todo("Write the lexer", TodoState::InProgress),
            todo("Run the tests", TodoState::Pending),
            todo("Read the spec", TodoState::Completed),
        ]),
        UiCommand::SetPlan(Some(PlanView {
            path: ".aura/plans/footer.plan.md".into(),
            name: "Fix the footer links".into(),
            todos: vec![todo("Write the lexer", TodoState::InProgress)],
            stage: Some("Building".into()),
            ..PlanView::default()
        })),
    ]);
    stage.draw();
    stage
}

#[test]
fn the_plans_dot_is_centred_with_the_drawers_dots_and_chevron() {
    for window in WINDOWS {
        let mut stage = planned(window);
        let shot = Shot::of(&mut stage);
        let plan = icon_cell(&stage, "Fix the footer links");
        let dot = icon_centre(&stage, &shot, (plan.x, plan.y));
        for label in ["TO-DO", "Write the lexer", "Run the tests"] {
            let cell = icon_cell(&stage, label);
            assert_eq!(cell.x, plan.x, "{window:?}: {label}'s icon cell");
            let centre = icon_centre(&stage, &shot, (cell.x, cell.y));
            assert!(
                (centre - dot).abs() <= SLACK,
                "{window:?}: the plan's dot at {dot}, {label}'s at {centre}"
            );
        }
    }
}

#[test]
fn the_plans_text_starts_in_the_drawers_text_columns() {
    for window in WINDOWS {
        let stage = planned(window);
        let at = |needle: &str| cell_of(&stage, needle).expect(needle);
        let (title, item) = (at("Fix the footer links"), at("Write the lexer"));
        let (detail, item_detail) = (at("plan · building"), at("In progress"));
        let x = |cell: ratatui::layout::Position| cell_point(&stage, cell.x, cell.y).x;
        assert_eq!(title.x, item.x, "{window:?}: the title's column");
        assert!((x(title) - x(item)).abs() < 0.5, "{window:?}: painted");
        assert_eq!(detail.x, item_detail.x, "{window:?}: the detail's column");
        assert!((x(detail) - x(item_detail)).abs() < 0.5, "{window:?}");
        assert_eq!(detail.y, title.y + 1, "{window:?}: the stage under it");
    }
}

#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn the_hovered_plan_fills_the_panel_from_line_to_line() {
    for window in WINDOWS {
        let mut stage = planned(window);
        let title = cell_of(&stage, "Fix the footer links").expect("drawn");
        stage
            .shell
            .pointer_moved(cell_point(&stage, title.x, title.y));
        stage.draw();
        let shot = Shot::of(&mut stage);
        let (left, right) = borders_beside(&stage, title);
        let x_of = |col: u16| cell_point(&stage, col, title.y).x as usize;
        let y = cell_point(&stage, title.x, title.y).y as usize;
        let hover = shot.at(x_of(left + 1), y);
        assert_ne!(hover, shot.background[..3], "{window:?}: the plan is lit");
        assert_eq!(shot.at(x_of(right - 1), y), hover, "{window:?}: right");
        // From each side line to the inset cell beside it, nothing but
        // the line and the fill.
        for (from, to, side) in [
            (x_of(left), x_of(left + 1), "left"),
            (x_of(right - 1), x_of(right), "right"),
        ] {
            let gap: Vec<usize> = (from..=to)
                .filter(|&x| shot.at(x, y) == shot.background[..3])
                .collect();
            assert!(gap.is_empty(), "{window:?}: the {side} edge leaves {gap:?}");
        }
        // Down the blank inset cells, from under the chat's bottom line's
        // row (the gap the list under the chat keeps, label or not) to
        // the bar's own line, all fill.
        let line_row = cell_point(&stage, left + 1, title.y - 1).y;
        let above = line_row + stage.shell.metrics.cell.height / 2.0;
        let border = (title.y + 1..stage.shell.rows)
            .find(|&row| stage.shell.shown_row(row)[usize::from(left)].symbol() == "├")
            .expect("the bar's bottom border");
        let below = cell_point(&stage, left + 1, border).y;
        let ys = (above + STROKE) as usize..=(below - STROKE) as usize;
        for x in [x_of(left + 1), x_of(right - 1)] {
            let unlit: Vec<usize> = ys.clone().filter(|&y| shot.at(x, y) != hover).collect();
            assert!(
                unlit.is_empty(),
                "{window:?}: at x {x} the fill misses {unlit:?} of {ys:?}"
            );
        }
    }
}
