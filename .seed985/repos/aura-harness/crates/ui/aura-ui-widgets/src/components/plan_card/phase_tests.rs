//! How a plan card groups its to-dos under phases: an explicit phase
//! first, a `Phase N:` prefix when none has one, and one flat list when
//! there are no phases.

use super::*;
use crate::components::{Activity, StatusDot};
use aura_ui::events::TodoState;

fn card(args: &str) -> PlanCard {
    let Activity::Tool(mut step) = Activity::tool("t1", PLAN_TOOL, args) else {
        unreachable!("a tool call")
    };
    step.status = ToolStatus::Success;
    PlanCard::of(&step).expect("a plan card")
}

/// The card's groups as (header, contents).
fn grouped(card: &PlanCard) -> Vec<(Option<&str>, Vec<&str>)> {
    (card.groups().into_iter())
        .map(|group| {
            let todos = group.todos.iter().map(|todo| todo.content.as_str());
            (group.phase, todos.collect())
        })
        .collect()
}

fn todos(contents: &[&str]) -> Vec<PlanCardTodo> {
    contents
        .iter()
        .map(|content| PlanCardTodo::new(content))
        .collect()
}

#[test]
fn explicit_phases_group_their_to_dos_and_a_missing_one_runs_on() {
    let card = card(
        r#"{"name":"P","todos":[
            {"id":"a","content":"Before"},
            {"id":"b","content":"Schema","phase":"Phase 1: Storage"},
            {"id":"c","content":"Index"},
            {"id":"d","content":"Phase 9: kept as written","phase":"Phase 2: API"}
        ]}"#,
    );
    assert_eq!(
        grouped(&card),
        [
            (None, vec!["Before"]),
            (Some("Phase 1: Storage"), vec!["Schema", "Index"]),
            (Some("Phase 2: API"), vec!["Phase 9: kept as written"]),
        ]
    );
}

#[test]
fn without_phases_a_phase_prefix_starts_one_and_is_cut_from_the_to_do() {
    let card = card(
        r#"{"name":"PQ hardening Phases 2-6","todos":[
            {"id":"a","content":"Rotate the keys"},
            {"id":"b","content":"Pin the suites"},
            {"id":"c","content":"Phase 3: Hybrid handshake"},
            {"id":"d","content":"Test vectors"},
            {"id":"e","content":"phase 4 - Audit"},
            {"id":"f","content":"Phase 4b."},
            {"id":"g","content":"PHASE 5 — Ship it"}
        ]}"#,
    );
    assert_eq!(
        grouped(&card),
        [
            (Some("Phase 2"), vec!["Rotate the keys", "Pin the suites"]),
            (Some("Phase 3"), vec!["Hybrid handshake", "Test vectors"]),
            (Some("Phase 4"), vec!["Audit"]),
            (Some("Phase 4b"), vec!["Phase 4b."]),
            (Some("Phase 5"), vec!["Ship it"]),
        ]
    );
}

#[test]
fn to_dos_before_phase_one_or_a_lettered_phase_have_no_phase() {
    for first in ["Phase 1: Start", "Phase 2a: Start"] {
        let phased = with_phases(todos(&["Setup", first]));
        assert_eq!(phased[0].phase, None, "{first}");
        assert!(phased[1].phase.is_some(), "{first}");
    }
}

#[test]
fn words_that_only_begin_like_a_phase_are_no_phase() {
    for content in [
        "Phased rollout: step one",
        "Phase out the old parser",
        "Phase: no number",
        "Phase 3 without a separator",
        "Phases 2-6 overview",
    ] {
        let phased = with_phases(todos(&[content]));
        assert_eq!(phased[0].phase, None, "{content}");
        assert_eq!(phased[0].content, content);
    }
}

#[test]
fn a_plan_without_phases_is_one_flat_untitled_group() {
    let card = card(
        r#"{"name":"P","todos":[{"id":"a","content":"Shard the store"},{"id":"b","content":"Split the hub"}]}"#,
    );
    assert_eq!(
        grouped(&card),
        [(None, vec!["Shard the store", "Split the hub"])]
    );
    assert!(card.todos.iter().all(|todo| todo.phase.is_none()));
}

#[test]
fn no_to_dos_make_no_groups() {
    assert!(card(r#"{"name":"P"}"#).groups().is_empty());
}

#[test]
fn each_to_do_takes_its_status_and_the_tasks_panels_mark() {
    let card = card(
        r#"{"name":"P","todos":[
            {"id":"a","content":"New"},
            {"id":"b","content":"Going","status":"in_progress"},
            {"id":"c","content":"Done","status":"completed"},
            {"id":"d","content":"Dropped","status":"cancelled"},
            {"id":"e","content":"Odd","status":"sideways"}
        ]}"#,
    );
    let states: Vec<TodoState> = card.todos.iter().map(|todo| todo.state).collect();
    assert_eq!(
        states,
        [
            TodoState::Pending,
            TodoState::InProgress,
            TodoState::Completed,
            TodoState::Cancelled,
            TodoState::Pending,
        ]
    );
    let marks: Vec<TaskMark> = (card.todos.iter())
        .map(|todo| TaskMark::of_state(todo.state))
        .collect();
    assert_eq!(
        marks,
        [
            TaskMark::NotStarted,
            TaskMark::Dot(StatusDot::Busy),
            TaskMark::Dot(StatusDot::Ok),
            TaskMark::Cancelled,
            TaskMark::NotStarted,
        ]
    );
}
