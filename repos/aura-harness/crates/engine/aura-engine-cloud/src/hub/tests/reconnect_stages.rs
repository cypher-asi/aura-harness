//! A reconnect reports its stages as they go: claiming the node, each
//! wait before a new try (its attempt and its delay), each try that
//! failed, then reattaching to the turn.

use super::reconnects::{answer_claims, mark, place_on, until_reconnected};
use super::*;
use crate::hub::RECONNECTED;
use crate::{BootEvent, BootStage, MachineStatus, StageState};
use std::time::Duration;

/// The boot events among `events`.
fn boot_events(events: &[RemoteEvent]) -> Vec<BootEvent> {
    events
        .iter()
        .filter_map(|event| match event {
            RemoteEvent::Boot(boot) => Some(boot.clone()),
            _ => None,
        })
        .collect()
}

/// `stage`'s states among `events`, in order.
fn states_of(events: &[BootEvent], stage: BootStage) -> Vec<StageState> {
    events
        .iter()
        .filter_map(|event| match event {
            BootEvent::Stage { stage: s, state } if *s == stage => Some(state.clone()),
            _ => None,
        })
        .collect()
}

/// What the reconnect said it waited on before each new try.
fn retry_waits(events: &[BootEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            BootEvent::Waiting {
                stage: BootStage::Claim,
                what: Some(what),
                ..
            } if what.starts_with("retrying") => Some(what.clone()),
            _ => None,
        })
        .collect()
}

/// What the reconnect said of each try that failed.
fn failed_tries(events: &[BootEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            BootEvent::Log {
                stage: BootStage::Claim,
                stderr: true,
                line,
            } => Some(line.as_str()),
            _ => None,
        })
        .filter(|line| line.starts_with("attempt "))
        .collect()
}

#[tokio::test]
async fn a_reconnect_plans_its_stages_and_reattaches_after_claiming() {
    let (hub, fake, _dir) = hub();
    answer_claims(&fake, false);
    let agent = AgentId::generate();
    place_on(&hub, &fake, agent, "aura-sc01-0101", MachineStatus::Running).await;
    hub.mark_turn(agent, mark("run-1"));
    let mut rx = hub.follow_turn(agent, mark("run-1"), CancellationToken::new());
    let all = until_reconnected(&mut rx).await;
    let events = boot_events(&all);
    assert_eq!(
        events.first(),
        Some(&BootEvent::Plan(vec![
            BootStage::Claim,
            BootStage::Reattach
        ]))
    );
    let claim = states_of(&events, BootStage::Claim);
    assert!(
        matches!(
            claim.as_slice(),
            [StageState::Started, StageState::Done { .. }]
        ),
        "{claim:?}"
    );
    // Its console ends once every stage is done: the reattach ends,
    // after the record caught up, before the stream says it reconnected.
    let reattach = states_of(&events, BootStage::Reattach);
    assert!(
        matches!(
            reattach.as_slice(),
            [StageState::Started, StageState::Done { .. }]
        ),
        "{reattach:?}"
    );
    assert!(
        matches!(all.last(), Some(RemoteEvent::Status(s)) if s == RECONNECTED),
        "{all:?}"
    );
    let reconnected_at = all.len() - 1;
    let reattached_at = all
        .iter()
        .position(|event| {
            matches!(
                event,
                RemoteEvent::Boot(BootEvent::Stage {
                    stage: BootStage::Reattach,
                    state: StageState::Done { .. },
                })
            )
        })
        .expect("reattached");
    assert!(reattached_at < reconnected_at);
    hub.shutdown();
}

#[tokio::test]
async fn a_machine_woken_for_a_marked_turn_shows_no_reattach_stage() {
    let (hub, fake, _dir) = hub();
    answer_claims(&fake, false);
    let agent = AgentId::generate();
    place_on(
        &hub,
        &fake,
        agent,
        "aura-sc01-0103",
        MachineStatus::Hibernated,
    )
    .await;
    hub.mark_turn(agent, mark("run-3"));
    let cancel = CancellationToken::new();
    let mut rx = hub.follow_turn(agent, mark("run-3"), cancel.clone());
    let all = tokio::time::timeout(Duration::from_secs(30), async {
        let mut all = Vec::new();
        while let Some(event) = rx.recv().await {
            let claimed = matches!(
                &event,
                RemoteEvent::Boot(BootEvent::Stage {
                    stage: BootStage::Claim,
                    state: StageState::Done { .. },
                })
            );
            all.push(event);
            if claimed {
                // Nothing runs there to follow: stop it, so the stream
                // ends with all it said.
                cancel.cancel();
            }
        }
        all
    })
    .await
    .expect("the stream ends");
    let boot = boot_events(&all);
    assert!(
        states_of(&boot, BootStage::Claim)
            .iter()
            .any(|state| matches!(state, StageState::Done { .. })),
        "{all:?}"
    );
    assert!(
        states_of(&boot, BootStage::Reattach).is_empty(),
        "a wake has no reattach stage: {all:?}"
    );
    assert!(
        !all.iter()
            .any(|e| matches!(e, RemoteEvent::Status(s) if s == RECONNECTED)),
        "{all:?}"
    );
    hub.shutdown();
}

#[tokio::test]
async fn each_retry_shows_its_attempt_and_delay_and_each_failed_try_why() {
    let (hub, fake, _dir) = hub();
    answer_claims(&fake, true);
    hub.set_reconnect_delays(vec![Duration::from_millis(5); 3]);
    let agent = AgentId::generate();
    place_on(&hub, &fake, agent, "aura-sc01-0102", MachineStatus::Running).await;
    hub.mark_turn(agent, mark("run-2"));
    let mut rx = hub.follow_turn(agent, mark("run-2"), CancellationToken::new());
    let events = boot_events(&until_reconnected(&mut rx).await);
    let waits = retry_waits(&events);
    assert_eq!(
        waits,
        [
            "retrying in 1s (attempt 2 of 4)",
            "retrying in 1s (attempt 3 of 4)",
            "retrying in 1s (attempt 4 of 4)",
        ]
    );
    let failed = failed_tries(&events);
    assert_eq!(failed.len(), 4, "{failed:?}");
    assert!(
        failed[0].starts_with("attempt 1 of 4 failed: "),
        "{failed:?}"
    );
    let claim = states_of(&events, BootStage::Claim);
    assert!(
        claim
            .iter()
            .any(|state| matches!(state, StageState::Failed(_))),
        "a failed try shows its reason: {claim:?}"
    );
    assert!(
        states_of(&events, BootStage::Reattach).is_empty(),
        "never reached"
    );
    hub.shutdown();
}

#[test]
fn a_retry_note_reads_its_delay_and_attempt() {
    assert_eq!(
        crate::hub::reconnect::retry_note(Duration::from_secs(5), 2, 5),
        "retrying in 5s (attempt 2 of 5)"
    );
}
