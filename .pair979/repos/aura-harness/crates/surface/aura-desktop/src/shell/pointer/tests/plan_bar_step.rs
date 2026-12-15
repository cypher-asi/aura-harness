//! The plan bar over the to-do drawer, painted with the share of the
//! step under way after its count, as the terminal UI draws it: the
//! desktop app draws the same label (`PlanView::progress_label`).

use super::support::cell_of;
use super::*;
use aura_ui::events::{PlanView, StepShare, TodoState, TodoView};

/// A chat whose agent builds a plan of three steps, the first done and
/// the second under way, at `step`.
fn planned(step: Option<StepShare>) -> Stage {
    let todo = |content: &str, state: TodoState| TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: None,
        task: None,
        blocked_by: None,
        ready: false,
        proof: None,
    };
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/footer.plan.md".into(),
        name: "Fix the footer links".into(),
        todos: vec![
            todo("Read the spec", TodoState::Completed),
            todo("Write the lexer", TodoState::InProgress),
            todo("Run the tests", TodoState::Pending),
        ],
        stage: Some("Building".into()),
        step,
        ..PlanView::default()
    }))]);
    stage.draw();
    stage
}

#[test]
fn the_plan_bar_paints_the_share_of_the_step_under_way() {
    let half = StepShare {
        step: 2,
        percent: 50,
    };
    let stage = planned(Some(half));
    let title = cell_of(&stage, "Fix the footer links").expect("the plan bar");
    let count = cell_of(&stage, "1/3 · 50%").expect("the count and the share");
    assert_eq!(count.y, title.y, "on the title's row");
}

#[test]
fn without_a_share_the_plan_bar_paints_the_count_alone() {
    let stage = planned(None);
    let count = cell_of(&stage, "1/3").expect("the count");
    let title = cell_of(&stage, "Fix the footer links").expect("the plan bar");
    assert_eq!(count.y, title.y);
    assert!(cell_of(&stage, "1/3 ·").is_none(), "no share");
}
