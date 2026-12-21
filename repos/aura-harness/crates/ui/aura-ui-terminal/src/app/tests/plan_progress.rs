//! A plan card in the chat follows its plan's steps as they move: each
//! `SetPlan` (the plan row under the chat) or `UpsertPlan` (the TASKS
//! panel's copy) that moves a step ticks the card's to-do off, live, in
//! the terminal's rows and in the doc handed to the desktop, with no
//! change to the `create_plan` call it was read from.

use super::*;
use crate::components::{TaskMark, PLAN_TOOL};
use crate::events::{PlanView, TodoState, TodoView, ToolData};
use crate::view::chat::Element;

const PATH: &str = ".aura/plans/ship_1.plan.md";

const ARGS: &str = r#"{"name":"Ship it","todos":[
    {"id":"a","content":"Write the code"},{"id":"b","content":"Ship"}]}"#;

/// An app whose chat shows the saved card of [`ARGS`].
fn card_shown() -> App {
    let mut app = App::new();
    submit(&mut app, "plan it");
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "plan1".to_string(),
        name: PLAN_TOOL.to_string(),
        args: ARGS.to_string(),
    }));
    app.process_command(UiCommand::CompleteTool {
        id: "plan1".to_string(),
        result: format!("Plan saved: {PATH}\nCreated plan 'Ship it'"),
        success: true,
    });
    app
}

/// The plan at `path` with its steps at `states`.
fn plan(path: &str, states: &[TodoState]) -> PlanView {
    let todos = (["Write the code", "Ship"].iter().zip(states))
        .map(|(content, state)| {
            serde_json::from_value::<TodoView>(serde_json::json!({
                "content": content, "state": state,
            }))
            .expect("a step")
        })
        .collect();
    PlanView {
        path: path.to_string(),
        name: "Ship it".to_string(),
        todos,
        ..PlanView::default()
    }
}

/// The states of the card handed to the front end, drawing it first.
fn card_states(app: &mut App) -> Vec<TodoState> {
    app.set_host_chat(true);
    drawn_text(app);
    let view = app.chat_view().expect("the chat is handed over");
    (view.doc.blocks.iter())
        .flat_map(|block| block.elements.iter())
        .find_map(|element| match element {
            Element::PlanCard(card) => Some(card.todos.iter().map(|todo| todo.state).collect()),
            _ => None,
        })
        .expect("a plan card")
}

#[test]
fn the_card_ticks_off_its_steps_as_the_plan_row_moves() {
    use TodoState::{Completed, InProgress, Pending};
    let mut app = card_shown();
    assert_eq!(card_states(&mut app), [Pending, Pending], "as written");
    app.process_command(UiCommand::SetPlan(Some(plan(PATH, &[InProgress, Pending]))));
    assert_eq!(card_states(&mut app), [InProgress, Pending]);
    app.process_command(UiCommand::SetPlan(Some(plan(
        PATH,
        &[Completed, InProgress],
    ))));
    assert_eq!(card_states(&mut app), [Completed, InProgress]);
}

#[test]
fn the_card_follows_the_tasks_panels_copy_of_its_plan_only() {
    use TodoState::{Completed, Pending};
    let mut app = card_shown();
    app.process_command(UiCommand::UpsertPlan(plan(
        ".aura/plans/other.plan.md",
        &[Completed, Completed],
    )));
    assert_eq!(card_states(&mut app), [Pending, Pending], "another plan");
    app.process_command(UiCommand::UpsertPlan(plan(PATH, &[Completed, Completed])));
    assert_eq!(card_states(&mut app), [Completed, Completed]);
}

#[test]
fn the_terminal_card_draws_the_moved_marks() {
    use TodoState::{Completed, InProgress};
    let mut app = card_shown();
    let done = TaskMark::of_state(Completed).glyph();
    let before = drawn_text(&mut app);
    assert!(!before.contains(done), "{before}");
    app.process_command(UiCommand::SetPlan(Some(plan(
        PATH,
        &[Completed, InProgress],
    ))));
    let after = drawn_text(&mut app);
    assert!(after.contains(done), "{after}");
}

#[test]
fn a_drawer_update_and_reconnect_move_even_an_active_card() {
    use TodoState::{Completed, InProgress, Pending};
    let mut app = card_shown();
    app.process_command(UiCommand::SetPlan(Some(plan(PATH, &[Pending, InProgress]))));
    assert_eq!(card_states(&mut app), [Pending, InProgress]);
    app.process_command(UiCommand::UpsertPlan(plan(PATH, &[InProgress, InProgress])));
    assert_eq!(card_states(&mut app), [InProgress, InProgress]);
    app.process_command(UiCommand::SetPlans(vec![plan(
        PATH,
        &[InProgress, Completed],
    )]));
    assert_eq!(card_states(&mut app), [InProgress, Completed]);
    app.process_command(UiCommand::UpsertPlan(plan(PATH, &[Pending, InProgress])));
    assert_eq!(
        card_states(&mut app),
        [Pending, InProgress],
        "explicit reopening"
    );
}
