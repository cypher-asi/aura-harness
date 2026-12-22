//! A cloud start a plan limit stopped holds its member as a turn on that
//! limit is held: until the limit resets, an account is linked or a model
//! call works. It is not retried on the start's timer, where each try
//! launched a machine only for its first model call to be refused again.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::recover::tick_at;
use aura_engine_cloud::CloudError;

const MINUTE_MS: u64 = 60_000;

fn now() -> u64 {
    aura_core_types::time::now_ms()
}

fn row(state: &LoopState<'_>, agent: AgentId) -> aura_ui::events::AgentSummary {
    state.hub.member_rows().remove(&agent).unwrap()
}

/// Every linked account is out: the hub refused before asking for a
/// machine, naming the reset.
fn every_account_out() -> CloudError {
    CloudError::PlanLimit(
        "Claude plan limit reached on every linked account; it resets in 1d 8h.".into(),
    )
}

/// The new machine's first model call was refused for its account's
/// limit, as VM 36's was: the node names no reset.
fn refused_at_readiness() -> CloudError {
    CloudError::Node {
        node: "aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-36".into(),
        op: "managed readiness task",
        message: "disposable task failed: model usage limit reached".into(),
    }
}

/// `member`'s start fails with `error` while it owes the coordinator one
/// report; the warnings its chat was shown.
async fn fail_start(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    commands: &mut mpsc::Receiver<UiCommand>,
    error: CloudError,
) -> Vec<String> {
    let member = fixture.second;
    let coordinator = channel_with_member(fixture).await;
    let mut notices = fixture.hub.take_notices();
    subagents::lock(&fixture.hub.cloud_members).insert(member);
    // A real placement has already passed the project-folder check.
    subagents::lock(&fixture.hub.hidden_members).remove(&member);
    state.cloud.begin_test_start(&state.hub, member);
    assign_footer_asking(fixture, coordinator, &code(fixture, member), "fix it").await;
    notices::handle_notice(state, notices.try_recv().unwrap()).await;
    drain(commands);

    state.cloud.fail_test_placement(member, error);
    cloud::handle_ended(state, cloud::Ended::Move(member)).await;
    let hex = member.to_hex();
    drain(commands)
        .into_iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .filter_map(|(_, command)| match command {
            UiCommand::ShowWarning(text) => Some(text),
            _ => None,
        })
        .collect()
}

/// `member` waits out a plan limit with its one piece of work kept, no
/// start retry spent and nothing failed.
fn assert_held_on_plan(state: &LoopState<'_>, member: AgentId) {
    assert!(state.hub.recovery.plan_wait(member).is_some());
    assert!(!state.hub.recovery.start_wait(member), "not a start retry");
    assert_eq!(state.hub.recovery.start_retries_used(member), 0);
    assert_eq!(state.hub.status.blocked_start(member, now(), 600_000), None);
    assert_eq!(state.hub.status.failure(member), None, "not failed");
    assert!(row(state, member).held_on_plan_limit);
    assert_eq!(
        channels::state_word(&state.hub, member),
        Some("held: plan limit")
    );
    assert!(state.hub.inbox.is_parked(member));
    assert_eq!(state.queued.len(member), 1, "its work is kept");
    assert_eq!(state.hub.inbox.owed_by(member), 1);
    assert!(!state.hub.is_running(member), "nothing runs here");
}

#[tokio::test]
async fn a_start_with_every_account_out_waits_for_the_reset_it_names() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let error = every_account_out();
    let why = error.to_string();
    let warned = fail_start(&fixture, &mut state, &mut commands, error).await;

    assert_held_on_plan(&state, member);
    assert_eq!(state.hub.recovery.plan_wait(member), Some(why));
    let [note] = warned.as_slice() else {
        panic!("one warning: {warned:?}");
    };
    assert_eq!(
        note,
        "Waiting on a plan limit: Claude plan limit reached on every linked account; it resets \
         in 1d 8h. Its work waits, and it starts on a cloud machine once the limit resets. It \
         is not started until then."
    );

    // Neither the start's ten-minute retry nor the half-hourly probe of
    // a limit naming no reset lets it go: a try would be refused again.
    for minutes in [11, 31, 24 * 60] {
        tick_at(&mut state, now() + minutes * MINUTE_MS).await;
        assert_held_on_plan(&state, member);
    }

    // Past the reset it is started. The fixture has no cloud to start
    // on, so that start fails as any does there: as a start, not a turn.
    tick_at(&mut state, now() + 33 * 60 * MINUTE_MS).await;
    assert!(!state.hub.recovery.is_held(member), "let go at the reset");
    let failed = state.hub.status.failure(member).unwrap();
    assert!(
        failed.contains("Could not start on a cloud machine"),
        "{failed}"
    );
    assert!(!state.hub.is_running(member), "nothing ran here instead");
}

#[tokio::test]
async fn a_start_the_model_refused_for_a_limit_is_held_not_retried_as_a_failed_start() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let warned = fail_start(&fixture, &mut state, &mut commands, refused_at_readiness()).await;

    assert_held_on_plan(&state, member);
    let [note] = warned.as_slice() else {
        panic!("one warning: {warned:?}");
    };
    assert!(
        note.starts_with("Waiting on a plan limit: node aura-vm-")
            && note.contains("model usage limit reached")
            && note.ends_with(
                "it starts on a cloud machine once a model call works again. A start is tried \
                 again every 30 minutes meanwhile."
            ),
        "{note}"
    );
    assert!(!note.contains("Retrying the start in"), "{note}");

    // The start's own timer does not try it.
    tick_at(&mut state, now() + 11 * MINUTE_MS).await;
    assert_held_on_plan(&state, member);

    // A linked account may have room: it is started at once.
    state.hub.recovery.linked_plans();
    tick_at(&mut state, now()).await;
    assert!(
        !state.hub.recovery.is_held(member),
        "tried on the new account"
    );
    let failed = state.hub.status.failure(member).unwrap();
    assert!(
        failed.contains("Could not start on a cloud machine"),
        "{failed}"
    );
}

#[tokio::test]
async fn a_node_failure_that_names_no_spent_limit_is_still_a_failed_start() {
    // A machine's name may hold any digits: only what the node said counts.
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let error = CloudError::Node {
        node: "aura-vm-4020000000000000000000000000402a-2".into(),
        op: "managed readiness task",
        message: "disposable task failed: model call failed".into(),
    };
    fail_start(&fixture, &mut state, &mut commands, error).await;
    assert_eq!(state.hub.recovery.plan_wait(member), None);
    assert!(state.hub.recovery.start_wait(member));
    assert_eq!(state.hub.recovery.start_retries_used(member), 1);
}
