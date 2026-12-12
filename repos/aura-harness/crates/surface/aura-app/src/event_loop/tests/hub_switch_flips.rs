//! A coordinator's footer switch flipped to the cloud on this computer's
//! hub (`event_loop/cloud/hub_switch.rs`), over the fake boxd: the first
//! flip offers the cloud hub and moves nothing, flipping back drops the
//! offer, a confirming flip whose move fails makes no hub, a running hub
//! lets the coordinator move at once, and a member's flip is as before.

use super::*;
use crate::event_loop::cloud::hub_switch::{after_move_ended, offer_waits, use_switch};
use crate::hub_switch::tests::{running_row, Rig};
use aura_store_db::NewChannel;
use aura_ui::host::PlacementView;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A new channel in a project at `dir`; returns its coordinator.
async fn coordinator(fixture: &Fixture, dir: &std::path::Path) -> AgentId {
    let project_id = Some(super::support::open_project(&fixture.hub, dir).0);
    let new = NewChannel {
        slug: "site".to_string(),
        title: "Website relaunch".to_string(),
        project_id,
        ..NewChannel::default()
    };
    channels::create_channel(&fixture.hub, new)
        .await
        .unwrap()
        .coordinator
}

/// Use `rig`'s switch, counting how often it is made.
fn with_rig(state: &LoopState<'_>, rig: &Rig) -> Arc<AtomicUsize> {
    let made = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&made);
    let switch = rig.switch.clone();
    use_switch(
        state,
        Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(switch.clone())
        }),
    );
    made
}

async fn flip(state: &mut LoopState<'_>, agent: AgentId, placement: PlacementView) {
    cloud::handle_set_placement(state, &agent.to_hex(), placement).await;
}

/// The first message to `agent`'s chat saying `needle`, waiting for the
/// task that sends it.
async fn said(commands: &mut mpsc::Receiver<UiCommand>, agent: AgentId, needle: &str) -> String {
    let hex = agent.to_hex();
    let wait = async {
        while let Some(command) = commands.recv().await {
            let UiCommand::ForAgent { agent_id, command } = command else {
                continue;
            };
            let text = match *command {
                UiCommand::ShowMessage(message) => message.content,
                UiCommand::Boot {
                    update: aura_ui::events::BootUpdate::End { summary, .. },
                    ..
                } => summary,
                _ => continue,
            };
            if agent_id == hex && text.contains(needle) {
                return text;
            }
        }
        panic!("the commands ended before {needle:?}");
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap_or_else(|_| panic!("nothing said {needle:?}"))
}

#[tokio::test]
async fn a_first_flip_offers_the_hub_and_moves_nothing() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let rig = Rig::new().await;
    rig.fake.add_member("u-2", "Grace", "member");
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_rig(&state, &rig);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let offer = said(&mut commands, coordinator, "no cloud hub yet").await;
    assert!(offer.contains("Grace (member)"), "{offer}");
    assert!(offer_waits(&state, coordinator));
    assert!(!state.cloud.is_moving(coordinator) && !state.cloud.is_cloud(coordinator));
    assert!(rig.writes().is_empty(), "{:?}", rig.writes());
}

#[tokio::test]
async fn flipping_back_declines_the_offer() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let rig = Rig::new().await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_rig(&state, &rig);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    said(&mut commands, coordinator, "no cloud hub yet").await;
    flip(&mut state, coordinator, PlacementView::Local).await;
    said(&mut commands, coordinator, "No cloud hub was made").await;
    assert!(!offer_waits(&state, coordinator));
    assert!(rig.writes().is_empty());
    assert!(rig.fake.machine("aura-hub-inst-1").is_none());
}

#[tokio::test]
async fn a_confirming_flip_whose_move_fails_makes_no_hub() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let rig = Rig::new().await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_rig(&state, &rig);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    said(&mut commands, coordinator, "no cloud hub yet").await;
    // The fixture has no boxd key, so the coordinator's own move fails.
    flip(&mut state, coordinator, PlacementView::Cloud).await;
    said(&mut commands, coordinator, "so no cloud hub was made").await;
    assert!(!offer_waits(&state, coordinator), "the offer was used");
    assert!(rig.writes().is_empty(), "{:?}", rig.writes());
}

#[tokio::test]
async fn with_a_running_hub_the_coordinator_moves_without_an_offer() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let rig = Rig::new().await;
    *rig.api.row.lock() = Some(running_row());
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_rig(&state, &rig);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    assert_eq!(made.load(Ordering::SeqCst), 1);
    assert!(!offer_waits(&state, coordinator));
    assert!(rig.writes().is_empty(), "the hub is left alone");
}

#[tokio::test]
async fn a_members_flip_never_reaches_the_hub() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let member = channels::add_agent(&fixture.hub, coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let rig = Rig::new().await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_rig(&state, &rig);

    flip(&mut state, member, PlacementView::Cloud).await;
    assert_eq!(made.load(Ordering::SeqCst), 0);
    assert!(!offer_waits(&state, member));
}

#[tokio::test]
async fn once_the_coordinator_moved_its_chat_shows_the_hub_being_made() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let rig = Rig::new().await;
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    let shown = rig.switch.survey().await.expect("surveyed");

    after_move_ended(&state, coordinator, (rig.switch.clone(), shown), true).await;
    let done = said(&mut commands, coordinator, "Your cloud hub runs on").await;
    assert!(done.contains("aura-hub-inst-1"), "{done}");
    let hub = rig.fake.machine("aura-hub-inst-1").expect("made");
    assert!(hub.isolated && !hub.shared);
    assert_eq!(rig.api.granted.lock().len(), 1);
}
