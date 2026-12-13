//! A coordinator's footer switch flipped on this computer's hub
//! (`event_loop/cloud/hub_switch.rs`), over a scripted aura-api: a flip to
//! the cloud moves the coordinator and has the hub run the members' build
//! (made, refreshed or woken), flipping back puts the hub to sleep once no
//! coordinator is in the cloud, aura-api's failures and refusals are said,
//! a member's flip is as before, and signed out the flip is refused.

use super::*;
use crate::event_loop::cloud::hub_switch::{
    after_move_ended, require_zid, use_build, use_switch, HUB_SLEEPS,
};
use crate::hub_switch::tests::{failed, ready, running_row, sample_build, view, Scripted};
use crate::hub_switch::StepError;
use aura_store_db::NewChannel;
use aura_ui::events::BootUpdate;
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

/// Use `hubs`'s switch, counting how often it is made, with the members'
/// cloud build [`sample_build`].
fn with_hubs(state: &LoopState<'_>, hubs: &Arc<Scripted>) -> Arc<AtomicUsize> {
    use_build(state, Ok(sample_build()));
    let made = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&made);
    let switch = hubs.switch();
    use_switch(
        state,
        Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(switch.clone())
        }),
    );
    made
}

/// aura-api making the hub in two steps.
fn making() -> Arc<Scripted> {
    Scripted::answering(vec![
        Ok(view("making", "machine", "Making the hub's machine")),
        Ok(view("making", "build", "Installing the hub")),
        Ok(ready("aura-hub-u1")),
    ])
}

async fn flip(state: &mut LoopState<'_>, agent: AgentId, placement: PlacementView) {
    cloud::handle_set_placement(state, &agent.to_hex(), placement).await;
}

/// What `agent`'s chat showed until a message or console end saying
/// `needle`: every console log line, and that text.
async fn shown(
    commands: &mut mpsc::Receiver<UiCommand>,
    agent: AgentId,
    needle: &str,
) -> (Vec<String>, String) {
    let hex = agent.to_hex();
    let mut lines = Vec::new();
    let wait = async {
        while let Some(command) = commands.recv().await {
            let UiCommand::ForAgent { agent_id, command } = command else {
                continue;
            };
            if agent_id != hex {
                continue;
            }
            let text = match *command {
                UiCommand::ShowMessage(message) => message.content,
                UiCommand::Boot {
                    update: BootUpdate::Log(logged),
                    ..
                } => {
                    lines.extend(logged.into_iter().map(|line| line.text));
                    continue;
                }
                UiCommand::Boot {
                    update: BootUpdate::End { summary, .. },
                    ..
                } => summary,
                _ => continue,
            };
            if text.contains(needle) {
                return text;
            }
        }
        panic!("the commands ended before {needle:?}");
    };
    let text = tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap_or_else(|_| panic!("nothing said {needle:?}"));
    (lines, text)
}

async fn said(commands: &mut mpsc::Receiver<UiCommand>, agent: AgentId, needle: &str) -> String {
    shown(commands, agent, needle).await.1
}

#[tokio::test]
async fn with_no_hub_the_coordinator_moves_and_its_chat_shows_the_hub_made() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_hubs(&state, &hubs);

    // The fixture has no boxd key, so the coordinator's own move fails;
    // the hub is made all the same.
    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let (lines, done) = shown(&mut commands, coordinator, "Your cloud hub is ready").await;
    assert_eq!(
        done,
        "Your cloud hub is ready on aura-hub-u1. The coordinator stays here; flip its switch to \
         the cloud again to move it."
    );
    for line in [
        "The coordinator didn't move to the cloud and stays here; making your cloud hub all \
         the same.",
        "Making the hub's machine",
        "Installing the hub",
        "Your cloud hub is up",
    ] {
        assert!(lines.iter().any(|l| l == line), "{line:?} in {lines:?}");
    }
    assert!(
        lines
            .iter()
            .any(|l| l.contains("aura 0123456789abcdef, the build your members run")),
        "{lines:?}"
    );
    assert_eq!(hubs.makes(), 3);
    assert!(hubs.builds.lock().iter().all(|b| *b == sample_build()));
    assert_eq!(hubs.calls.lock().0, 1, "asked once whether a hub runs");
}

#[tokio::test]
async fn once_the_coordinator_moved_the_console_says_it_runs_in_the_cloud() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    use_build(&state, Ok(sample_build()));

    after_move_ended(&state, coordinator, hubs.switch(), true).await;
    let done = said(&mut commands, coordinator, "Your cloud hub is ready").await;
    assert_eq!(
        done,
        "Your cloud hub is ready on aura-hub-u1. The coordinator runs in the cloud."
    );
}

#[tokio::test]
async fn with_a_running_hub_the_flip_has_it_run_the_members_build_on_the_console() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
    *hubs.row.lock() = Some(running_row());
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    assert_eq!(made.load(Ordering::SeqCst), 1);
    said(
        &mut commands,
        coordinator,
        "Your cloud hub is ready on aura-hub-u1",
    )
    .await;
    assert_eq!(*hubs.calls.lock(), (1, 1), "one make, answered ready");
    assert_eq!(hubs.builds.lock().as_slice(), &[sample_build()]);
}

#[tokio::test]
async fn without_a_cloud_build_the_hub_isnt_made_and_the_chat_says_why() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_hubs(&state, &hubs);
    use_build(&state, Err("no build provider holds it".into()));

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "wasn't made").await;
    assert!(done.contains("no cloud build for it to run"), "{done}");
    assert!(done.contains("no build provider holds it"), "{done}");
    assert_eq!(hubs.makes(), 0);
}

#[tokio::test]
async fn flipping_back_brings_the_coordinator_home_and_puts_the_hub_to_sleep() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Local).await;
    said(&mut commands, coordinator, HUB_SLEEPS).await;
    assert_eq!(made.load(Ordering::SeqCst), 1);
    assert_eq!(*hubs.calls.lock(), (0, 0), "nothing is made");
    assert_eq!(*hubs.sleeps.lock(), 1);
    assert!(!state.cloud.is_moving(coordinator) && !state.cloud.is_cloud(coordinator));
}

#[tokio::test]
async fn a_failed_make_is_said_in_the_chat() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = Scripted::answering(vec![Ok(failed("the hub's checks failed"))]);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "wasn't made").await;
    assert!(
        done.starts_with("Your cloud hub wasn't made: the hub's checks failed.")
            && done.contains("aura cloud activate"),
        "{done}"
    );
}

#[tokio::test]
async fn aura_apis_refusal_is_said_in_the_chat() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let why = "aura-api refused (429 TOO_MANY_HUBS): too many";
    let hubs = Scripted::answering(vec![Err(StepError::Refused(why.into()))]);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "wasn't made").await;
    assert!(done.contains("TOO_MANY_HUBS"), "{done}");
    assert_eq!(hubs.makes(), 1);
}

#[tokio::test]
async fn aura_api_unreachable_keeps_the_coordinator_here() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    *hubs.down.lock() = true;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let note = said(&mut commands, coordinator, "stays here").await;
    assert!(note.contains("unreachable"), "{note}");
    assert!(!state.cloud.is_moving(coordinator));
    assert_eq!(hubs.makes(), 0);
}

#[tokio::test]
async fn a_members_flip_never_reaches_aura_api() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let member = channels::add_agent(&fixture.hub, coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_hubs(&state, &hubs);

    flip(&mut state, member, PlacementView::Cloud).await;
    flip(&mut state, member, PlacementView::Local).await;
    assert_eq!(made.load(Ordering::SeqCst), 0);
    assert_eq!(*hubs.calls.lock(), (0, 0));
    assert_eq!(*hubs.sleeps.lock(), 0);
}

#[tokio::test]
async fn signed_out_the_flip_is_refused() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_hubs(&state, &hubs);
    require_zid(&state);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    said(&mut commands, coordinator, aura_config::ZID_REQUIRED_NOTICE).await;
    assert_eq!(made.load(Ordering::SeqCst), 0);
    assert_eq!(*hubs.calls.lock(), (0, 0));
    assert!(!state.cloud.is_moving(coordinator));
}
