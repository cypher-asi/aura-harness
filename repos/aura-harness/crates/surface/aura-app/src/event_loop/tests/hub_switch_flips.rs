//! A coordinator's footer switch flipped on this computer's hub
//! (`event_loop/cloud/hub_switch.rs`), over a scripted aura-api: a flip to
//! the cloud moves the coordinator and asks aura-api to make, refresh or
//! wake the hub, flipping back puts the hub to sleep once no
//! coordinator is in the cloud, aura-api's failures and refusals are said,
//! a member's flip is as before, and signed out the flip is refused.

use super::*;
mod archived;
mod managed_recall;
mod resumed;
use crate::event_loop::cloud::hub_switch::{require_zid, use_switch, HUB_SLEEPS};
use crate::hub_switch::tests::{failed, ready, running_row, view, Scripted};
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

/// Use `hubs`'s switch, counting how often it is made.
fn with_hubs(state: &LoopState<'_>, hubs: &Arc<Scripted>) -> Arc<AtomicUsize> {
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

async fn already_placed(state: &mut LoopState<'_>, agent: AgentId, dir: &std::path::Path) {
    let (hub, fake) = super::cancelled_starts::hub_placing(agent, dir).await;
    resumed::allow_claim(&fake);
    state.cloud = cloud::CloudState::with_hub(hub);
}

#[tokio::test]
async fn failed_placement_does_not_start_a_hub_or_issue_a_second_error() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    with_hubs(&state, &hubs);
    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "").await;
    assert!(done.contains("cloud agents need the main store"), "{done}");
    assert!(!state.cloud.is_cloud(coordinator));
    assert_eq!(*hubs.calls.lock(), (0, 0));
    assert!(hubs.enabled.lock().is_empty());
}

#[tokio::test]
async fn selecting_cloud_again_reuses_the_coordinator_and_only_activates_the_hub() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    *hubs.down.lock() = true; // discovery is unnecessary even when unavailable
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    already_placed(&mut state, coordinator, dir.path()).await;
    with_hubs(&state, &hubs);
    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let (lines, done) = shown(&mut commands, coordinator, "Your cloud hub is ready").await;
    assert!(done.contains("already runs in the cloud"), "{done}");
    assert!(state.cloud.is_cloud(coordinator));
    for line in [
        "Making the hub's machine",
        "Installing the hub",
        "Your cloud hub is up",
    ] {
        assert!(lines.iter().any(|l| l == line), "{line:?} in {lines:?}");
    }
    assert_eq!(*hubs.calls.lock(), (0, 3));
    assert_eq!(*hubs.enabled.lock(), ["h1"]);
}

#[tokio::test]
async fn a_running_hub_still_gets_an_activation_request() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
    *hubs.row.lock() = Some(running_row());
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    already_placed(&mut state, coordinator, dir.path()).await;
    let made = with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    assert_eq!(made.load(Ordering::SeqCst), 1);
    said(
        &mut commands,
        coordinator,
        "Your cloud hub is ready on aura-hub-u1",
    )
    .await;
    assert_eq!(*hubs.calls.lock(), (0, 1), "one make, answered ready");
    assert_eq!(*hubs.enabled.lock(), ["h1"]);
}

#[tokio::test]
async fn a_missing_release_is_reported_without_retrying() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let why = "aura-api refused (503 HUB_RELEASE_UNAVAILABLE): no release";
    let hubs = Scripted::answering(vec![Err(StepError::Refused(why.into()))]);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    already_placed(&mut state, coordinator, dir.path()).await;
    with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "Cloud hub activation failed").await;
    assert!(done.contains(why), "{done}");
    assert_eq!(hubs.makes(), 1);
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
    already_placed(&mut state, coordinator, dir.path()).await;
    with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "Cloud hub activation failed").await;
    assert!(
        done.contains("Cloud hub activation failed. the hub's checks failed.")
            && done.contains("Select Cloud again"),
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
    already_placed(&mut state, coordinator, dir.path()).await;
    with_hubs(&state, &hubs);

    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "Cloud hub activation failed").await;
    assert!(done.contains("TOO_MANY_HUBS"), "{done}");
    assert_eq!(hubs.makes(), 1);
}

#[tokio::test]
async fn retry_after_grant_failure_keeps_the_same_coordinator() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
    *hubs.denied.lock() = Some("grant unavailable".into());
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    already_placed(&mut state, coordinator, dir.path()).await;
    with_hubs(&state, &hubs);
    let mut ended = state.cloud.take_ended();
    flip(&mut state, coordinator, PlacementView::Cloud).await;
    let done = said(&mut commands, coordinator, "grant unavailable").await;
    assert!(!done.contains("is ready"));
    let end = tokio::time::timeout(Duration::from_secs(5), ended.recv())
        .await
        .unwrap()
        .unwrap();
    cloud::handle_ended(&mut state, end).await;
    assert!(state.cloud.is_cloud(coordinator));
    *hubs.denied.lock() = None;
    flip(&mut state, coordinator, PlacementView::Cloud).await;
    said(&mut commands, coordinator, "Your cloud hub is ready").await;
    assert_eq!(*hubs.calls.lock(), (0, 2));
    assert_eq!(*hubs.enabled.lock(), ["h1", "h1"]);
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

#[tokio::test]
async fn a_failed_coordinator_recall_keeps_the_hub_awake() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let (hub, _provider) = super::cancelled_starts::hub_placing(coordinator, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(hub);
    let made = with_hubs(&state, &hubs);
    let mut ended = state.cloud.take_ended();
    flip(&mut state, coordinator, PlacementView::Local).await;
    assert_eq!(made.load(Ordering::SeqCst), 0, "no sleep before recall");
    let move_end = tokio::time::timeout(Duration::from_secs(10), ended.recv())
        .await
        .unwrap()
        .unwrap();
    cloud::handle_ended(&mut state, move_end).await;
    assert!(state.cloud.is_cloud(coordinator));
    assert_eq!(made.load(Ordering::SeqCst), 0);
    assert_eq!(*hubs.sleeps.lock(), 0);
}

#[tokio::test]
async fn concurrent_returns_sleep_only_after_the_last_coordinator_is_home() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let first = coordinator(&fixture, dir.path()).await;
    let second = channels::create_channel(
        &fixture.hub,
        NewChannel {
            slug: "docs".into(),
            title: "Documentation".into(),
            ..NewChannel::default()
        },
    )
    .await
    .unwrap()
    .coordinator;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_hubs(&state, &hubs);
    let owner = state.auth.owner();
    state.cloud.begin_test_move(first);
    state.cloud.begin_test_move(second);
    cloud::handle_ended(&mut state, cloud::Ended::Returned(first, owner.clone())).await;
    assert_eq!(made.load(Ordering::SeqCst), 0);
    cloud::handle_ended(&mut state, cloud::Ended::Returned(second, owner)).await;
    said(&mut commands, second, HUB_SLEEPS).await;
    assert_eq!(*hubs.sleeps.lock(), 1);
}

#[tokio::test]
async fn an_account_change_during_recall_cannot_sleep_the_new_users_hub() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let coordinator = coordinator(&fixture, dir.path()).await;
    let hubs = making();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let made = with_hubs(&state, &hubs);
    let previous = aura_core_auth::Owner::Zid {
        user_id: "previous".into(),
    };
    state.cloud.begin_test_move(coordinator);
    cloud::handle_ended(&mut state, cloud::Ended::Returned(coordinator, previous)).await;
    assert_eq!(made.load(Ordering::SeqCst), 0);
}

async fn next_boot(commands: &mut mpsc::Receiver<UiCommand>) -> (String, BootUpdate) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(cmd) = commands.recv().await {
            if let UiCommand::ForAgent { command, .. } = cmd {
                if let UiCommand::Boot { id, update } = *command {
                    return (id, update);
                }
            }
        }
        panic!("UI disconnected");
    })
    .await
    .expect("a boot update")
}

async fn expect_reconnecting(commands: &mut mpsc::Receiver<UiCommand>) -> String {
    let (console, begin) = next_boot(commands).await;
    assert!(matches!(begin, BootUpdate::Begin { .. }));
    loop {
        let (id, update) = next_boot(commands).await;
        assert_eq!(console, id);
        match update {
            BootUpdate::Waiting { what: Some(_), .. } => break,
            BootUpdate::Stage { .. } => {}
            other => panic!("unexpected update during reconnect: {other:?}"),
        }
    }
    console
}

#[tokio::test]
async fn clicking_during_reconnect_shows_one_console_and_continues_once() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let (hub, fake) = super::cancelled_starts::hub_placing(agent, dir.path()).await;
    resumed::allow_claim(&fake);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
    let made = with_hubs(&state, &hubs);
    let (release, held) = tokio::sync::oneshot::channel::<()>();
    state.cloud.connect_for_test(
        hub,
        tokio::spawn(async {
            held.await.unwrap();
        }),
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        flip(&mut state, agent, PlacementView::Cloud).await;
        flip(&mut state, agent, PlacementView::Cloud).await;
    })
    .await
    .expect("the UI must return while the connection is held");
    let console = expect_reconnecting(&mut commands).await;
    assert!(state.cloud.is_moving(agent));
    assert_eq!(made.load(Ordering::SeqCst), 1);
    assert_eq!(*hubs.calls.lock(), (0, 0));
    release.send(()).unwrap();
    let connected = state.cloud.connected().await;
    cloud::finish_connection(&mut state, connected, true).await;
    loop {
        let (id, update) = next_boot(&mut commands).await;
        assert_eq!(console, id);
        assert!(!matches!(update, BootUpdate::Begin { .. }));
        if let BootUpdate::End { ok, summary } = update {
            assert!(
                ok && summary.contains("already runs in the cloud"),
                "{summary}"
            );
            break;
        }
    }
    assert_eq!(*hubs.calls.lock(), (0, 1));
    assert_eq!(*hubs.enabled.lock(), ["h1"]);
}

#[tokio::test]
async fn failed_reconnection_releases_the_pending_switch_without_a_launch() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let hubs = making();
    with_hubs(&state, &hubs);
    let task = tokio::spawn(std::future::pending::<()>());
    task.abort();
    state
        .cloud
        .connect_for_test(super::startup_cloud::cloud(&fixture, &dir), task);
    flip(&mut state, agent, PlacementView::Cloud).await;
    let connected = state.cloud.connected().await;
    cloud::finish_connection(&mut state, connected, true).await;
    said(&mut commands, agent, "reconnection failed").await;
    assert!(!state.cloud.is_moving(agent));
    assert_eq!(*hubs.calls.lock(), (0, 0));
}
