//! A plan card following its plan's steps as they move.

use super::*;
use crate::components::Activity;
use aura_ui::events::{TodoState, TodoView};

const ARGS: &str = r#"{"name":"Ship it","todos":[
    {"id":"a","content":"Phase 1: Write the code"},
    {"id":"b","content":"Test   it"},
    {"id":"c","content":"Ship"}]}"#;

fn step(result: Option<&str>) -> ToolStep {
    let Activity::Tool(mut step) = Activity::tool("t1", PLAN_TOOL, ARGS) else {
        unreachable!("a tool call")
    };
    step.status = ToolStatus::Success;
    step.result = result.map(str::to_string);
    step
}

fn steps(steps: &[(&str, TodoState)]) -> Vec<TodoView> {
    (steps.iter())
        .map(|(content, state)| {
            serde_json::from_value(serde_json::json!({ "content": content, "state": state }))
                .expect("a step")
        })
        .collect()
}

fn states(card: &PlanCard) -> Vec<TodoState> {
    card.todos.iter().map(|todo| todo.state).collect()
}

#[test]
fn a_card_takes_its_steps_states_by_position() {
    use TodoState::{Completed, InProgress, Pending};
    let mut card = PlanCard::of(&step(None)).expect("a card");
    assert_eq!(states(&card), [Pending; 3], "as the call wrote them");
    card.follow(&steps(&[
        ("x", Completed),
        ("y", InProgress),
        ("z", Pending),
    ]));
    assert_eq!(states(&card), [Completed, InProgress, Pending]);
}

#[test]
fn a_card_with_other_steps_matches_them_by_what_they_say() {
    use TodoState::{Completed, InProgress, Pending};
    let mut card = PlanCard::of(&step(None)).expect("a card");
    card.follow(&steps(&[
        ("Ship", InProgress),
        ("Phase 1: Write the code", Completed),
    ]));
    assert_eq!(
        states(&card),
        [Completed, Pending, InProgress],
        "an unmatched to-do keeps its state"
    );
}

#[test]
fn only_a_saved_call_names_the_plan_it_follows() {
    let saved = "Plan saved: .aura/plans/ship_1.plan.md\nCreated plan 'Ship it'";
    assert_eq!(
        saved_plan_path(&step(Some(saved))),
        Some(".aura/plans/ship_1.plan.md")
    );
    assert_eq!(saved_plan_path(&step(Some("Created plan"))), None);
    assert_eq!(saved_plan_path(&step(None)), None);
    let mut running = step(Some(saved));
    running.status = ToolStatus::Running;
    assert_eq!(saved_plan_path(&running), None);
}
