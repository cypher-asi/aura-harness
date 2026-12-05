use super::super::Planning;
use super::*;

const fn end(wrote_plan: Option<&str>) -> TurnEnd<'_> {
    TurnEnd {
        ok: true,
        wrote_plan,
        shipped: false,
        asked: false,
    }
}

fn plan(path: &str) -> ReviewedPlan {
    ReviewedPlan {
        path: path.to_string(),
        name: "Login".to_string(),
        text: "---\nname: Login\n---\n".to_string(),
        at_ms: 1,
        channel_id: "c1".to_string(),
    }
}

/// Plan-only work whose first plan, at `p`, waits for review.
fn reviewing() -> (Flows, AgentId) {
    let flows = Flows::default();
    let agent = AgentId::generate();
    let coordinator = AgentId::generate();
    flows.hand_out(agent);
    flows.request_review(agent, coordinator, "Login");
    assert_eq!(flows.begin(agent), Some(Planning::Starts));
    let next = flows.turn_ended(agent, end(Some("p")));
    assert_eq!(next, Next::AwaitReview("p".to_string()));
    assert!(next.defers_answer(), "the report waits for the build");
    flows.set_reviewed(agent, plan("p"));
    (flows, agent)
}

#[test]
fn plain_work_is_built_right_after_its_plan() {
    let flows = Flows::default();
    let agent = AgentId::generate();
    flows.hand_out(agent);
    flows.begin(agent);
    assert_eq!(
        flows.turn_ended(agent, end(Some("p"))),
        Next::Build("p".to_string())
    );
    assert_eq!(flows.stage(agent), Some(Stage::Building));
    assert!(flows.reviews().is_empty());
}

#[test]
fn a_plan_only_plan_waits_for_review_and_nothing_builds_it() {
    let (flows, agent) = reviewing();
    assert_eq!(flows.stage(agent), Some(Stage::Reviewing));
    assert!(!flows.take_finished(agent));
    assert_eq!(flows.plan_of(agent), None, "nothing to build yet");
    // A turn that isn't the plan's own (no begin) leaves it waiting.
    assert_eq!(flows.turn_ended(agent, end(Some("q"))), Next::Normal);
    assert_eq!(flows.stage(agent), Some(Stage::Reviewing));
    let reviews = flows.reviews();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].0, agent);
    assert!(!reviews[0].2, "waiting, not revising");
}

#[test]
fn a_revision_goes_back_to_review_and_one_without_a_plan_leaves_it_waiting() {
    let (flows, agent) = reviewing();
    assert_eq!(flows.begin(agent), Some(Planning::GoesOn));
    assert!(flows.reviews()[0].2, "revising");
    assert_eq!(
        flows.turn_ended(agent, end(Some("p2"))),
        Next::AwaitReview("p2".to_string())
    );
    flows.begin(agent);
    let asked = TurnEnd {
        asked: true,
        ..end(None)
    };
    assert_eq!(flows.turn_ended(agent, asked), Next::Normal);
    assert_eq!(flows.stage(agent), Some(Stage::Reviewing));
    flows.begin(agent);
    let failed = TurnEnd {
        ok: false,
        ..end(None)
    };
    flows.turn_ended(agent, failed);
    assert_eq!(flows.stage(agent), Some(Stage::Reviewing), "still waits");
    assert!(!flows.take_finished(agent));
}

#[test]
fn proceeding_as_written_builds_the_plan_under_review() {
    let (flows, agent) = reviewing();
    let before = flows.review_generation();
    assert_eq!(flows.approve(agent, false), Some("p".to_string()));
    assert!(flows.review_generation() > before);
    assert_eq!(flows.stage(agent), Some(Stage::Building));
    assert_eq!(flows.plan_of(agent).as_deref(), Some("p"));
    assert!(flows.review_of(agent).is_none(), "reviewed");
    assert_eq!(flows.approve(agent, false), None, "once");
}

#[test]
fn proceeding_with_edits_builds_the_rewritten_plan() {
    let (flows, agent) = reviewing();
    assert_eq!(flows.approve(agent, true), Some("p".to_string()));
    assert_eq!(flows.stage(agent), Some(Stage::Planning));
    assert_eq!(flows.begin(agent), Some(Planning::GoesOn));
    assert_eq!(
        flows.turn_ended(agent, end(Some("p"))),
        Next::Build("p".to_string())
    );
    assert!(flows.review_of(agent).is_none());

    // A rewrite that wrote no plan builds the approved one as it was.
    let (flows, agent) = reviewing();
    flows.approve(agent, true);
    flows.begin(agent);
    assert_eq!(
        flows.turn_ended(agent, end(None)),
        Next::Build("p".to_string())
    );
}

#[test]
fn a_plan_only_task_can_be_built_unplanned_and_left() {
    let (flows, agent) = reviewing();
    assert!(flows.build_unplanned(agent), "implement in its own chat");
    assert_eq!(flows.stage(agent), Some(Stage::Building));
    assert!(flows.review_of(agent).is_none());

    let (flows, agent) = reviewing();
    flows.leave(agent);
    assert_eq!(flows.stage(agent), None);
    assert!(flows.reviews().is_empty(), "nothing left behind");
}

#[test]
fn a_review_outlives_a_restart() {
    let (flows, agent) = reviewing();
    let records = flows.records(|_| false);
    assert_eq!(records[0].stage, Stage::Reviewing);
    assert!(!records[0].pending, "its member waits on the user");
    let restored = Flows::default();
    restored.restore(&records);
    assert_eq!(restored.review_of(agent), flows.review_of(agent));
    assert_eq!(restored.approve(agent, false), Some("p".to_string()));
}
