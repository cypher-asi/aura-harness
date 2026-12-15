//! An update of an old node shows every stage, from checking whether it
//! may run to claiming the node again, and when it may not run now, why
//! each stage after the check is skipped.

use super::updates::old_node_and_a_build;
use super::*;
use crate::{BootEvent, BootStage, StageState};

/// What `boot`'s console heard: each stage and how it went, in order.
async fn heard(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<BootEvent>,
) -> Vec<(BootStage, StageState)> {
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let BootEvent::Stage { stage, state } = event {
            seen.push((stage, state));
        }
    }
    seen
}

#[tokio::test]
async fn an_update_on_a_turns_way_in_shows_each_stage_in_order() {
    let (hub, _fake, _dir, agent, _installed, _said) = old_node_and_a_build().await;
    let (boot, mut rx) = BootReporter::channel();
    hub.current_node(&agent.to_hex(), &boot)
        .await
        .expect("a node to run the turn on");
    drop(boot);
    let done: Vec<BootStage> = heard(&mut rx)
        .await
        .into_iter()
        .filter(|(_, state)| matches!(state, StageState::Done { .. }))
        .map(|(stage, _)| stage)
        .filter(|stage| crate::hub::node_update::UPDATE_STAGES.contains(stage))
        .collect();
    assert_eq!(done, crate::hub::node_update::UPDATE_STAGES);
}

#[tokio::test]
async fn an_update_held_off_by_a_turn_says_why_on_each_stage_it_skips() {
    let (hub, _fake, _dir, agent, installed, _said) = old_node_and_a_build().await;
    hub.mark_turn(
        agent,
        TurnMark {
            run_id: "run-1".into(),
            started_ms: now_ms(),
            head: 0,
            label: "Fix the build".into(),
            model: None,
            titled: false,
        },
    );
    let (boot, mut rx) = BootReporter::channel();
    hub.current_node(&agent.to_hex(), &boot)
        .await
        .expect("the node the turn runs on");
    drop(boot);
    assert!(!installed.load(std::sync::atomic::Ordering::SeqCst));
    let seen = heard(&mut rx).await;
    assert!(
        seen.iter()
            .any(|(stage, state)| *stage == BootStage::CheckVersion
                && matches!(state, StageState::Done { .. })),
        "holding off isn't a failure: {seen:?}"
    );
    let skipped = seen
        .iter()
        .filter(|(_, state)| matches!(state, StageState::Skipped(why) if why.contains("a turn is marked")))
        .count();
    assert_eq!(skipped, 5, "every stage after the check: {seen:?}");
    assert!(
        seen.iter().all(|(_, state)| !matches!(state, StageState::Skipped(why) if !why.contains("update deferred"))),
        "each says the running turn defers the update: {seen:?}"
    );
}
