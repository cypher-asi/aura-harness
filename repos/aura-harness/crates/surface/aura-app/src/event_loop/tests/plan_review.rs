//! `/plan` in a coordinator's chat: the work it hands out is plan only.
//! The member's plan waits for the user's review in the channel; the user
//! proceeds, as written or edited, or cancels, and nothing is built before
//! that. Plain work still builds right after its plan.

use super::finished_members::run_out;
use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::factory::flow::Stage;
use crate::event_loop::factory::review;
use crate::event_loop::inbox as owed;
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::lock;
use aura_exec_tools::todo::task_cancelled_line;
use aura_ui::events::{ChannelCommand, PlanDecision, PlanReviewAnswer};
use aura_ui::{ApprovalLevel, PermissionMode};

/// The brief the scripted model answers by writing the plan "Login form".
const BRIEF: &str = "Add a login form: write a plan for it";

/// A channel whose member, on this computer, may write and build without
/// asking, the loop's state over it, and the notices of the hub.
struct Setup {
    coordinator: AgentId,
    member: AgentId,
    notices: mpsc::UnboundedReceiver<Notice>,
}

async fn setup(fixture: &Fixture, state: &mut LoopState<'_>) -> Setup {
    let coordinator = channel_with_member(fixture).await;
    let member = fixture.second;
    let notices = fixture.hub.take_notices();
    let allowed = Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo);
    state.hub.set_permissions(member, allowed);
    owed::restore_saved(state).await;
    Setup {
        coordinator,
        member,
        notices,
    }
}

/// Assign [`BRIEF`] to the member in a coordinator turn that started from
/// the user's `/plan` (`plan_turn`) or from a plain message, and run the
/// member's work until it has nothing left to do. Returns what the
/// coordinator was told.
async fn assign_and_run(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    setup: &mut Setup,
    plan_turn: bool,
) -> String {
    let asked = if plan_turn {
        "/plan add a login form"
    } else {
        "Add a login form"
    };
    state
        .hub
        .factory_flows
        .note_prompt(setup.coordinator, asked);
    let worker = code(fixture, setup.member);
    let said = assign_footer_asking(fixture, setup.coordinator, &worker, BRIEF).await;
    let assignment = setup.notices.try_recv().unwrap();
    notices::handle_notice(state, assignment).await;
    run_out(state, done, setup.member).await;
    said
}

fn answer(setup: &Setup, decision: PlanDecision) -> PlanReviewAnswer {
    PlanReviewAnswer {
        coordinator: setup.coordinator.to_hex(),
        member: setup.member.to_hex(),
        decision,
    }
}

/// Whether `texts` hold one that starts the build of a plan.
fn built(texts: &[String]) -> bool {
    texts
        .iter()
        .any(|text| text.starts_with("Implement the plan in"))
}

#[tokio::test]
async fn work_assigned_for_a_plan_request_waits_for_review_with_nothing_built() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;

    let said = assign_and_run(&fixture, &mut state, &mut done, &mut setup, true).await;
    assert!(said.contains("Plan only"), "{said}");
    let asked = user_texts(&state, member);
    assert!(
        asked[0].contains(owed_note()),
        "the brief says so: {asked:?}"
    );

    assert_eq!(
        state.hub.factory_flows.stage(member),
        Some(Stage::Reviewing)
    );
    assert_eq!(
        state.hub.mode_of(member),
        PermissionMode::Plan,
        "it can't build"
    );
    assert!(!built(&user_texts(&state, member)), "nothing built");
    assert_eq!(state.hub.inbox.owed_by(member), 1, "its report waits");
    assert!(!state.hub.is_running(member));
    let reviews = state.hub.factory_flows.reviews();
    let plan = reviews[0]
        .1
        .plan
        .clone()
        .expect("the plan is kept for review");
    assert_eq!(plan.name, "Login form");
    assert!(
        plan.text.contains("A login form on the home page."),
        "{}",
        plan.text
    );

    // The stall sweep leaves it alone: it waits on the user.
    for _ in 0..5 {
        crate::event_loop::stalls::sweep(&mut state).await;
    }
    assert!(!state.hub.is_running(member));
    review_is_sent(&state, &mut commands, member).await;
}

/// The channel's chat is sent `member`'s plan waiting for review, once.
async fn review_is_sent(
    state: &LoopState<'_>,
    commands: &mut mpsc::Receiver<UiCommand>,
    member: AgentId,
) {
    let _ = drain(commands);
    review::sync_ui(state).await;
    let sent = drain(commands);
    let listed = sent.iter().any(|(_, command)| {
        matches!(command, UiCommand::Channel(ChannelCommand::PlanReviews { reviews, .. })
            if reviews.len() == 1 && reviews[0].member == member.to_hex() && !reviews[0].revising)
    });
    assert!(listed, "the channel's chat is sent the review: {sent:?}");
    review::sync_ui(state).await;
    assert!(drain(commands).is_empty(), "sent once per change");
}

fn owed_note() -> &'static str {
    "Plan only: research, write the plan"
}

#[tokio::test]
async fn proceeding_builds_the_plan_as_written() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;
    assign_and_run(&fixture, &mut state, &mut done, &mut setup, true).await;

    let go = answer(&setup, PlanDecision::Proceed { edited: None });
    review::answer(&mut state, go).await;
    assert!(state.hub.factory_flows.review_of(member).is_none());
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Building));
    run_out(&mut state, &mut done, member).await;

    assert!(built(&user_texts(&state, member)));
    assert_eq!(
        state.hub.factory_flows.stage(member),
        None,
        "built, then shipped"
    );
    assert_eq!(state.hub.inbox.owed_by(member), 0, "its report went out");
}

#[tokio::test]
async fn proceeding_with_edits_rewrites_the_plan_then_builds_it() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;
    assign_and_run(&fixture, &mut state, &mut done, &mut setup, true).await;

    let edited = "# Login form\n\nA login form in the header instead.".to_string();
    let go = answer(
        &setup,
        PlanDecision::Proceed {
            edited: Some(edited),
        },
    );
    review::answer(&mut state, go).await;
    run_out(&mut state, &mut done, member).await;

    let texts = user_texts(&state, member);
    let rewrite =
        (texts.iter()).position(|text| text.contains("A login form in the header instead."));
    let build = texts
        .iter()
        .position(|text| text.starts_with("Implement the plan in"));
    assert!(
        rewrite.expect("the edits went to the member") < build.expect("then it built"),
        "{texts:?}"
    );
    assert_eq!(state.hub.factory_flows.stage(member), None);
}

#[tokio::test]
async fn cancelling_archives_the_member_and_cancels_the_todo() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;
    assign_and_run(&fixture, &mut state, &mut done, &mut setup, true).await;

    review::answer(&mut state, answer(&setup, PlanDecision::Cancel)).await;

    assert!(lock(&state.hub.registry).find(member).unwrap().archived);
    assert_eq!(state.hub.factory_flows.stage(member), None);
    assert!(state.hub.factory_flows.reviews().is_empty());
    assert_eq!(state.hub.inbox.owed_by(member), 0);
    assert!(!state.hub.is_running(member), "nothing built");
    assert_eq!(state.queued.len(member), 0, "nor queued");
    let replies: Vec<Notice> = std::iter::from_fn(|| setup.notices.try_recv().ok()).collect();
    let cancelled = replies.iter().any(|notice| {
        notice.to == setup.coordinator && notice.prompt.contains(&task_cancelled_line("3"))
    });
    assert!(
        cancelled,
        "the coordinator's todo is cancelled: {replies:?}"
    );
    review::answer(&mut state, answer(&setup, PlanDecision::Cancel)).await;
}

#[tokio::test]
async fn plain_work_still_builds_right_after_its_plan() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;

    let said = assign_and_run(&fixture, &mut state, &mut done, &mut setup, false).await;
    assert!(!said.contains("Plan only"), "{said}");
    assert!(built(&user_texts(&state, member)), "built with no approval");
    assert!(state.hub.factory_flows.reviews().is_empty());
    assert_eq!(state.hub.factory_flows.stage(member), None);
}

#[tokio::test]
async fn a_member_that_leaves_plan_mode_itself_builds_and_its_channel_hears_the_review_ended() {
    use crate::event_loop::mode_tools::ModeToolKind;
    use crate::event_loop::modes::self_switch;
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;
    assign_and_run(&fixture, &mut state, &mut done, &mut setup, true).await;
    let _ = drain(&mut commands);

    // It is told to wait for the review, but it is never locked in.
    let left = self_switch::handle(&mut state, member, ModeToolKind::Exit).await;
    let left = left.expect("it may always leave");
    assert_eq!(left.mode, PermissionMode::Agent);
    assert!(left.text.contains("no longer waits"), "{}", left.text);

    assert_eq!(state.hub.mode_of(member), PermissionMode::Agent);
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Building));
    assert!(state.hub.factory_flows.review_of(member).is_none());
    assert!(state.hub.factory_flows.reviews().is_empty(), "no card left");
    assert!(self_switch::left_review_post("Footer").contains("Footer"));
    let told = "its plan no longer waits for your review";
    let shown = drain(&mut commands);
    assert!(
        shown
            .iter()
            .any(|(_, command)| format!("{command:?}").contains(told)),
        "the channel hears it under the member's name: {shown:?}"
    );
}

#[tokio::test]
async fn more_work_revises_a_plan_under_review_and_a_fresh_task_ends_the_review() {
    use crate::event_loop::inbox::{assign, AssignArgs};
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let mut setup = setup(&fixture, &mut state).await;
    let member = setup.member;
    assign_and_run(&fixture, &mut state, &mut done, &mut setup, true).await;

    // The coordinator passes the user's changes on: the plan is revised
    // and reviewed again, never built. Only the user starts that build.
    assign_and_run(&fixture, &mut state, &mut done, &mut setup, false).await;
    assert_eq!(
        state.hub.factory_flows.stage(member),
        Some(Stage::Reviewing)
    );
    assert_eq!(state.hub.mode_of(member), PermissionMode::Plan);
    assert!(!built(&user_texts(&state, member)), "nothing built");

    // A fresh task that is not plan only is other work: the old review
    // goes as it is sent, so its plan is built right after it is written.
    let args = AssignArgs {
        to: Some(code(&fixture, member).to_lowercase()),
        subject: "Signup".to_string(),
        prompt: BRIEF.to_string(),
        fresh: Some(true),
        ..AssignArgs::default()
    };
    assign(&fixture.hub, setup.coordinator, args).await.unwrap();
    assert!(state.hub.factory_flows.review_of(member).is_none());
    assert!(state.hub.factory_flows.reviews().is_empty());
    let fresh = std::iter::from_fn(|| setup.notices.try_recv().ok())
        .find(|notice| notice.to == member)
        .expect("the fresh task");
    notices::handle_notice(&mut state, fresh).await;
    run_out(&mut state, &mut done, member).await;
    assert!(built(&user_texts(&state, member)), "built with no review");
    assert!(state.hub.factory_flows.reviews().is_empty());
    assert_ne!(state.hub.mode_of(member), PermissionMode::Plan);
}
