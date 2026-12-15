use super::*;
use aura_exec_tools::plan_tools::{PlanMeta, PlanTodo};
use aura_exec_tools::todo::TodoStatus;

fn plan(statuses: &[TodoStatus]) -> PlanFile {
    PlanFile {
        meta: PlanMeta {
            name: "Bench".into(),
            todos: statuses
                .iter()
                .enumerate()
                .map(|(at, status)| PlanTodo {
                    id: format!("t{at}"),
                    content: format!("Step {at}"),
                    status: *status,
                    assignee: None,
                    phase: None,
                })
                .collect(),
            ..PlanMeta::default()
        },
        body: "The body.".into(),
    }
}

const PATH: &str = ".aura/plans/bench_00000001.plan.md";

#[test]
fn the_plan_the_hub_follows_is_laid_over_a_stale_machine_file() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    let stale = plan(&[TodoStatus::Pending, TodoStatus::Pending]).render();
    flows.progress.start(
        agent,
        PATH,
        plan(&[TodoStatus::Completed, TodoStatus::Completed]),
    );
    let other = (".aura/plans/old.plan.md".to_string(), stale.clone());
    let plans = with_progress(&flows, agent, vec![(PATH.into(), stale), other.clone()]);
    let laid = PlanFile::parse(&plans[0].1).unwrap();
    assert_eq!(laid.progress(), (2, 2));
    assert_eq!(laid.body, "The body.", "the machine's body stays");
    assert_eq!(plans[1], other, "other plans are as read");
}

#[test]
fn a_restarted_hub_takes_the_plan_the_flow_builds_from_the_machine() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    let text = plan(&[TodoStatus::Completed, TodoStatus::Pending]).render();
    let plans = vec![(PATH.to_string(), text)];
    assert_eq!(with_progress(&flows, agent, plans.clone()), plans);
    assert!(flows.progress.get(agent).is_none(), "not in the flow");

    flows.assign(agent);
    flows.build_unplanned(agent);
    flows.restore(&[super::super::flow::FlowRecord {
        agent,
        stage: Stage::Building,
        plan: Some(PATH.into()),
        prompt: None,
        pending: false,
        handed_out: false,
        review: None,
    }]);
    with_progress(&flows, agent, plans);
    let view = tracked_view(&flows, agent).expect("adopted");
    assert_eq!(view.progress(), (1, 2));
    assert_eq!(view.stage.as_deref(), Some("Building"));
}

#[test]
fn while_the_flow_builds_the_strip_is_its_plan_even_when_done() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    flows
        .progress
        .start(agent, PATH, plan(&[TodoStatus::Completed]));
    assert_eq!(staged_strip(&flows, agent, None), None, "not in the flow");
    flows.assign(agent);
    flows.build_unplanned(agent);
    let strip = staged_strip(&flows, agent, None).expect("the plan it builds");
    assert_eq!(strip.progress(), (1, 1));
    assert_eq!(strip.stage.as_deref(), Some("Building"));
}

#[test]
fn steps_follow_the_list_only_while_the_plan_builds() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    flows
        .progress
        .start(agent, PATH, plan(&[TodoStatus::Pending]));
    let done = todo_items(&plan(&[TodoStatus::Completed]));
    follow_turn(&flows, agent, Some(Stage::Planning), &done);
    let built = flows.progress.get(agent).unwrap();
    assert_eq!(
        built.plan.progress(),
        (0, 1),
        "a planning turn's list is its own"
    );
    follow_turn(&flows, agent, Some(Stage::Building), &done);
    let built = flows.progress.get(agent).unwrap();
    assert_eq!(built.plan.progress(), (1, 1));
}

#[test]
fn a_plan_a_turn_shows_keeps_the_factorys_stage() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    let view = || {
        view_of(
            PATH,
            plan(&[TodoStatus::Pending]),
            &PlanTasks::default(),
            None,
        )
    };
    assert_eq!(
        with_stage(Some(&flows), agent, view()).stage,
        None,
        "no factory"
    );
    flows.assign(agent);
    flows.begin(agent);
    let planning = with_stage(Some(&flows), agent, view());
    assert_eq!(planning.stage.as_deref(), Some("Planning"));
    flows.build_unplanned(agent);
    let building = with_stage(Some(&flows), agent, view());
    assert_eq!(building.stage.as_deref(), Some("Building"));
    assert_eq!(with_stage(None, agent, view()).stage, None);
}

#[test]
fn a_plan_written_and_built_in_one_turn_moves_its_row() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    flows.progress.start(
        agent,
        ".aura/plans/old.plan.md",
        plan(&[TodoStatus::Pending]),
    );
    flows.assign(agent);
    flows.begin(agent);
    let input = r#"{"name":"Fresh","todos":[{"id":"t0","content":"Step 0"},
        {"id":"t1","content":"Step 1"}]}"#;
    let calls = &flows.progress.calls;
    calls.started(agent, "c1", "create_plan");
    calls.input(agent, "c1", input);
    let saved = format!("Plan saved: {PATH}");
    let (path, written) = calls.ended(agent, "c1", (&saved, true)).expect("a plan");
    flows.progress.start(agent, &path, written);
    // The turn goes on to edit files: it builds, with no turn ending.
    flows.build_unplanned(agent);
    let list = todo_items(&plan(&[TodoStatus::Completed, TodoStatus::InProgress]));
    assert!(flows.progress.follow(agent, &list));
    let row = tracked_view(&flows, agent).expect("the plan it builds");
    assert_eq!(row.name, "Fresh", "not the last task's plan");
    assert_eq!(row.path, PATH);
    assert_eq!(row.progress_label(), "1/2");
}

#[test]
fn the_cloud_row_carries_the_share_of_the_step_under_way() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    let statuses = [
        TodoStatus::Completed,
        TodoStatus::InProgress,
        TodoStatus::Pending,
    ];
    flows.progress.start(agent, PATH, plan(&statuses));
    flows.assign(agent);
    flows.build_unplanned(agent);
    assert!(follows_sub_work(&flows, agent));
    let row = tracked_view(&flows, agent).expect("the plan it builds");
    assert_eq!(
        (row.progress(), row.step),
        ((1, 3), None),
        "nothing finished"
    );
    flows.step_work.call_started(agent, "call-1", "task");
    assert!(flows.step_work.call_ended(agent, "call-1", true));
    let row = tracked_view(&flows, agent).expect("the plan it builds");
    let share = aura_ui::events::StepShare {
        step: 2,
        percent: 50,
    };
    assert_eq!((row.progress(), row.step), ((1, 3), Some(share)));
    assert_eq!(row.progress_label(), "1/3 · 50%");
}
