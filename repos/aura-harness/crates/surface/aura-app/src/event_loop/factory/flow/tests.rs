use super::*;

const fn end(wrote_plan: Option<&str>) -> TurnEnd<'_> {
    TurnEnd {
        ok: true,
        wrote_plan,
        shipped: false,
        asked: false,
    }
}

/// A turn that ended asking the user something, with no plan.
const fn asked() -> TurnEnd<'static> {
    TurnEnd {
        asked: true,
        ..end(None)
    }
}

/// A flow whose task's work started.
fn planning() -> (Flows, AgentId) {
    started(Flows::assign)
}

/// A flow whose task, handed out to its agent, started.
fn handed_out() -> (Flows, AgentId) {
    started(Flows::hand_out)
}

fn started(give: fn(&Flows, AgentId)) -> (Flows, AgentId) {
    let flows = Flows::default();
    let agent = AgentId::generate();
    give(&flows, agent);
    assert_eq!(flows.begin(agent), Some(Planning::Starts));
    (flows, agent)
}

#[test]
fn a_written_plan_is_built_next_and_the_answer_waits() {
    let (flows, agent) = planning();
    let next = flows.turn_ended(agent, end(Some(".aura/plans/x.plan.md")));
    assert_eq!(next, Next::Build(".aura/plans/x.plan.md".to_string()));
    assert!(next.defers_answer());
    assert_eq!(flows.stage(agent), Some(Stage::Building));
}

#[test]
fn a_built_plan_that_was_not_pushed_is_shipped_then_the_flow_ends() {
    let (flows, agent) = planning();
    flows.turn_ended(agent, end(Some("p")));
    let next = flows.turn_ended(agent, end(None));
    assert_eq!(next, Next::AskToShip);
    assert!(next.defers_answer());
    assert_eq!(flows.turn_ended(agent, end(None)), Next::Normal);
    assert_eq!(flows.stage(agent), None);
}

#[test]
fn a_build_that_pushed_ends_the_flow() {
    let shipped = TurnEnd {
        shipped: true,
        ..end(None)
    };
    assert_eq!(
        advance(Some(Stage::Building), shipped),
        (None, Next::Normal)
    );
}

#[test]
fn a_turn_that_asked_instead_of_planning_keeps_planning() {
    let (flows, agent) = planning();
    assert_eq!(flows.turn_ended(agent, asked()), Next::Normal);
    assert_eq!(
        flows.begin(agent),
        Some(Planning::GoesOn),
        "the reply comes back to planning"
    );
    assert_eq!(
        flows.turn_ended(agent, end(Some("p"))),
        Next::Build("p".to_string())
    );
}

#[test]
fn rewriting_the_same_plan_file_counts_as_a_written_plan() {
    let (flows, agent) = planning();
    // The agent's old plan is at the same path; it ran create_plan again.
    assert_eq!(
        flows.turn_ended(agent, end(Some(".aura/plans/task.plan.md"))),
        Next::Build(".aura/plans/task.plan.md".to_string())
    );
}

#[test]
fn a_task_for_a_busy_agent_plans_only_once_its_work_starts() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    flows.assign(agent);
    // The turn running when it came ends, even having written a plan.
    assert_eq!(flows.turn_ended(agent, end(Some("old"))), Next::Normal);
    assert_eq!(flows.stage(agent), Some(Stage::Assigned));
    assert_eq!(flows.begin(agent), Some(Planning::Starts));
    assert_eq!(flows.stage(agent), Some(Stage::Planning));
}

#[test]
fn a_failed_planning_turn_leaves_plan_mode_and_others_just_end() {
    let failed = TurnEnd {
        ok: false,
        ..end(Some("p"))
    };
    assert_eq!(
        advance(Some(Stage::Planning), failed),
        (None, Next::LeftPlanning)
    );
    for stage in [Stage::Building, Stage::Shipping] {
        assert_eq!(advance(Some(stage), failed), (None, Next::Normal));
    }
}

#[test]
fn agents_outside_the_flow_are_left_alone() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    assert_eq!(flows.begin(agent), None);
    assert_eq!(advance(None, end(Some("p"))), (None, Next::Normal));
}

#[test]
fn leaving_ends_the_flow() {
    let (flows, agent) = planning();
    flows.turn_ended(agent, end(Some("p")));
    flows.leave(agent);
    assert_eq!(flows.stage(agent), None);
}

#[test]
fn a_planning_turn_that_finishes_without_a_plan_or_a_question_ends_the_flow() {
    // The task needed no plan: the agent answered and was done. Before,
    // it stayed "planning" for good and went back to plan mode.
    let (flows, agent) = planning();
    assert_eq!(flows.turn_ended(agent, end(None)), Next::LeftPlanning);
    assert_eq!(flows.stage(agent), None, "out of the flow");
    assert_eq!(flows.begin(agent), None, "its next turn doesn't plan");
}

#[test]
fn a_planning_turn_that_pushed_ends_the_flow_as_done() {
    let (flows, agent) = handed_out();
    let shipped = TurnEnd {
        shipped: true,
        ..end(None)
    };
    assert_eq!(flows.turn_ended(agent, shipped), Next::LeftPlanning);
    assert_eq!(flows.stage(agent), None);
    assert!(flows.take_finished(agent));
}

/// A turn that pushed what it built.
const fn shipped() -> TurnEnd<'static> {
    TurnEnd {
        shipped: true,
        ..end(None)
    }
}

#[test]
fn a_task_is_finished_once_shipped_or_answered_without_a_plan() {
    let (flows, agent) = handed_out();
    flows.turn_ended(agent, end(Some("p")));
    assert!(!flows.take_finished(agent), "a written plan is built next");
    flows.turn_ended(agent, end(None));
    assert!(!flows.take_finished(agent), "built, not shipped yet");
    flows.turn_ended(agent, shipped());
    assert!(flows.take_finished(agent), "shipped when asked to");
    assert!(!flows.take_finished(agent), "heard once");

    let (flows, agent) = handed_out();
    flows.turn_ended(agent, end(None));
    assert!(flows.take_finished(agent), "a task that needed no plan");
}

#[test]
fn a_typed_task_never_marks_its_agent_finished() {
    let (flows, agent) = planning();
    flows.turn_ended(agent, end(None));
    assert!(!flows.take_finished(agent), "answered");

    let (flows, agent) = planning();
    flows.turn_ended(agent, end(Some("p")));
    flows.turn_ended(agent, shipped());
    assert_eq!(flows.stage(agent), None, "done");
    assert!(!flows.take_finished(agent), "shipped");
}

#[test]
fn a_task_handed_out_stays_so_across_a_restart() {
    let (flows, agent) = handed_out();
    let records = flows.records(|_| true);
    assert!(records[0].handed_out);
    let restored = Flows::default();
    restored.restore(&records);
    restored.turn_ended(agent, end(None));
    assert!(restored.take_finished(agent));
}

#[test]
fn a_task_left_open_is_not_finished() {
    let (flows, agent) = handed_out();
    flows.turn_ended(agent, asked());
    assert!(!flows.take_finished(agent), "it waits for the answer");

    let failed = TurnEnd {
        ok: false,
        ..shipped()
    };
    for stage in [Stage::Planning, Stage::Building, Stage::Shipping] {
        assert!(!finishes(Some(stage), &failed), "{stage:?}");
    }
    assert!(
        !finishes(Some(Stage::Shipping), &end(None)),
        "a ship that didn't push: its work waits"
    );
    assert!(!finishes(Some(Stage::Assigned), &shipped()));
    assert!(!finishes(None, &shipped()), "no task");
}

#[test]
fn a_new_task_forgets_that_the_last_one_finished() {
    let (flows, agent) = handed_out();
    flows.turn_ended(agent, end(None));
    flows.assign(agent);
    assert!(!flows.take_finished(agent));
    // Nor is the typed task that follows handed out.
    assert_eq!(flows.begin(agent), Some(Planning::Starts));
    flows.turn_ended(agent, end(None));
    assert!(!flows.take_finished(agent));
}

#[test]
fn a_late_workspace_check_cannot_consume_a_new_tasks_completion() {
    let (flows, agent) = handed_out();
    flows.turn_ended(agent, end(None));
    assert!(flows.defer_finished(agent));
    let old = flows.begin_check(agent, vec![agent]).unwrap();
    assert!(flows.pending_finished().is_empty());
    flows.hand_out(agent);
    flows.begin(agent);
    flows.turn_ended(agent, end(None));
    assert!(flows.defer_finished(agent));
    let new = flows.begin_check(agent, vec![agent]).unwrap();
    assert_eq!(flows.end_check(agent, old, true), None);
    assert_eq!(flows.end_check(agent, old, false), None);
    assert_eq!(flows.end_check(agent, new, true), Some(vec![agent]));
}

#[test]
fn a_delivered_report_is_pending_until_new_work_calls_it_off() {
    let flows = Flows::default();
    let (sub_agent, member) = (AgentId::new([7; 32]), AgentId::new([8; 32]));
    flows.report_delivered(sub_agent);
    assert_eq!(flows.pending_finished(), vec![sub_agent], "settled already");
    assert!(flows.work_came(sub_agent));
    assert!(flows.pending_finished().is_empty());
    assert!(!flows.work_came(sub_agent), "called off once");

    // A member's completion is not a sub-agent's: work for it keeps it.
    flows.hand_out(member);
    flows.begin(member);
    flows.turn_ended(member, end(None));
    assert!(flows.defer_finished(member));
    assert!(!flows.work_came(member));
    assert_eq!(flows.pending_finished(), vec![member]);
}

#[test]
fn work_that_follows_on_builds_at_once_and_is_shipped_as_a_planned_build_is() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    assert!(flows.build_on(agent), "in no flow, it builds");
    assert_eq!(flows.stage(agent), Some(Stage::Building));
    assert_eq!(flows.begin(agent), None, "its turn doesn't plan");
    assert_eq!(flows.turn_ended(agent, end(None)), Next::AskToShip);
    assert_eq!(flows.turn_ended(agent, shipped()), Next::Normal);
    assert!(
        flows.take_finished(agent),
        "handed out, so done once shipped"
    );

    // A build under way takes it in; planning and a review are not cut.
    let (flows, agent) = handed_out();
    assert!(!flows.build_on(agent), "its task is still to be planned");
    assert_eq!(flows.stage(agent), Some(Stage::Planning));
    flows.turn_ended(agent, end(Some("p")));
    assert!(flows.build_on(agent));
    assert_eq!(flows.stage(agent), Some(Stage::Building));
}

#[test]
fn a_member_that_plans_on_its_own_has_its_plan_built_after_the_turn() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    flows.replan(agent);
    assert!(flows.plans(agent));
    assert_eq!(
        flows.turn_ended(agent, end(Some("p"))),
        Next::Build("p".to_string())
    );
    // Mid-build, it may plan again.
    flows.replan(agent);
    assert_eq!(flows.stage(agent), Some(Stage::Planning));
    assert_eq!(flows.begin(agent), Some(Planning::GoesOn));
}
