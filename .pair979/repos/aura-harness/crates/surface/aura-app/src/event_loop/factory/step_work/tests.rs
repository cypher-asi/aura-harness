use super::*;

fn step(id: &str, state: TodoState) -> TodoView {
    TodoView {
        id: Some(id.into()),
        content: format!("Step {id}"),
        state,
        assignee: None,
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    }
}

/// A plan of three steps: the first done, the second as `second`.
fn steps(second: TodoState) -> Vec<TodoView> {
    vec![
        step("s1", TodoState::Completed),
        step("s2", second),
        step("s3", TodoState::Pending),
    ]
}

fn item(id: &str, content: &str, status: TodoStatus) -> TodoItem {
    TodoItem {
        id: id.into(),
        content: content.into(),
        status,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

/// The member's list: the plan's three steps, the second in progress,
/// then `extras` of its own.
fn list(extras: &[TodoStatus]) -> Vec<TodoItem> {
    let mut items = vec![
        item("s1", "Step s1", TodoStatus::Completed),
        item("s2", "Step s2", TodoStatus::InProgress),
        item("s3", "Step s3", TodoStatus::Pending),
    ];
    for (at, status) in extras.iter().enumerate() {
        items.push(item(&format!("x{at}"), &format!("Piece {at}"), *status));
    }
    items
}

const PATH: &str = ".aura/plans/p.plan.md";

fn percent(share: Option<StepShare>) -> Option<u8> {
    share.map(|share| share.percent)
}

#[test]
fn extra_items_finishing_move_the_step_under_way() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    use TodoStatus::{Completed, Pending};
    work.note_todos(agent, &plan, &list(&[Completed, Pending, Pending]));
    let (share, moved) = work.share(agent, PATH, &plan);
    assert_eq!(
        share,
        Some(StepShare {
            step: 2,
            percent: 25
        })
    );
    assert!(moved);
    work.note_todos(agent, &plan, &list(&[Completed, Completed, Completed]));
    assert_eq!(percent(work.share(agent, PATH, &plan).0), Some(75));
    assert_eq!(percent(work.last(agent, PATH, &plan)), Some(75));
    let next = steps(TodoState::Completed);
    assert_eq!(work.last(agent, PATH, &next), None, "its step closed");
    assert_eq!(work.last(agent, "other", &plan), None, "another plan");
}

#[test]
fn helper_tasks_finishing_move_the_step_under_way() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    assert_eq!(work.share(agent, PATH, &plan), (None, false));
    for id in ["a", "b"] {
        work.call_started(agent, id, TASK_TOOL_NAME);
        work.call_input(agent, id, r#"{"prompt": "do a piece"}"#);
    }
    assert!(work.call_ended(agent, "a", true));
    let (share, moved) = work.share(agent, PATH, &plan);
    // One done of two calls, plus the step's own wrap-up.
    assert_eq!(percent(share), Some(33));
    assert!(moved);
    assert_eq!(work.share(agent, PATH, &plan), (share, false), "unchanged");
}

#[test]
fn a_new_piece_of_work_never_lowers_the_share() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    work.call_started(agent, "a", TASK_TOOL_NAME);
    work.call_ended(agent, "a", true);
    assert_eq!(percent(work.share(agent, PATH, &plan).0), Some(50));
    for id in ["b", "c", "d"] {
        work.call_started(agent, id, TASK_TOOL_NAME);
    }
    assert_eq!(percent(work.share(agent, PATH, &plan).0), Some(50));
}

#[test]
fn finished_sub_work_stays_short_of_the_whole_step() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    for at in 0..300 {
        let id = format!("c{at}");
        work.call_started(agent, &id, TASK_TOOL_NAME);
        work.call_ended(agent, &id, true);
    }
    assert_eq!(percent(work.share(agent, PATH, &plan).0), Some(99));
}

#[test]
fn a_step_closing_moves_the_count_and_starts_the_next_step_at_none() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    work.note_todos(agent, &plan, &list(&[TodoStatus::Completed]));
    assert!(work.share(agent, PATH, &plan).0.is_some());
    let next = steps(TodoState::Completed);
    let (share, moved) = work.share(agent, PATH, &next);
    assert_eq!(share, None, "step 3 has no finished sub-work");
    assert!(moved);
    // Sub-work of the next step counts for it, at its own place.
    work.call_started(agent, "a", TASK_TOOL_NAME);
    work.call_ended(agent, "a", true);
    let share = work.share(agent, PATH, &next).0;
    assert_eq!(share.map(|share| share.step), Some(3));
}

#[test]
fn a_step_without_sub_work_has_no_share() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::Pending);
    work.note_todos(agent, &plan, &list(&[]));
    work.call_started(agent, "read", "read_file");
    assert!(!work.call_ended(agent, "read", true), "not a helper");
    assert_eq!(work.share(agent, PATH, &plan), (None, false));
    let done = vec![step("s1", TodoState::Completed)];
    assert_eq!(work.share(agent, PATH, &done).0, None, "nothing under way");
}

#[test]
fn calls_that_move_on_their_own_or_fail_are_not_counted() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let inputs = [
        (r#"{"prompt": "x", "todo_id": "s2"}"#, true),
        (r#"{"prompt": "x", "spawn_mode": "detached"}"#, true),
        (r#"{"prompt": "x"}"#, false),
    ];
    for (at, (input, ok)) in inputs.into_iter().enumerate() {
        let id = format!("c{at}");
        work.call_started(agent, &id, TASK_TOOL_NAME);
        work.call_input(agent, &id, input);
        assert!(!work.call_ended(agent, &id, ok), "{input} ok={ok}");
    }
    let plan = steps(TodoState::InProgress);
    assert_eq!(work.share(agent, PATH, &plan).0, None);
}

#[test]
fn a_stream_reset_drops_open_calls() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    work.call_started(agent, "a", TASK_TOOL_NAME);
    work.drop_open(agent);
    assert!(!work.call_ended(agent, "a", true));
}

#[test]
fn a_new_plan_starts_the_work_over() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    work.call_started(agent, "a", TASK_TOOL_NAME);
    work.call_ended(agent, "a", true);
    assert!(work.share(agent, PATH, &plan).0.is_some());
    let (share, moved) = work.share(agent, ".aura/plans/next.plan.md", &plan);
    assert_eq!(share, None);
    assert!(moved);
}

#[test]
fn a_list_with_ids_of_its_own_has_no_extras() {
    let work = StepWork::default();
    let agent = AgentId::generate();
    let plan = steps(TodoState::InProgress);
    let own = vec![
        item("1", "First", TodoStatus::Completed),
        item("2", "Second", TodoStatus::Completed),
        item("3", "Third", TodoStatus::InProgress),
    ];
    work.note_todos(agent, &plan, &own);
    assert_eq!(work.share(agent, PATH, &plan).0, None);
}
