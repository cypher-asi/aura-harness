//! A provider outage must not stop the UI loop or send cloud work locally.

use super::load::loop_inbox;
use super::*;
use crate::event_loop::inbox::Resume;
use crate::event_loop::startup::Startup;
use aura_engine_cloud::{hub::CloudHub, snapshots::AuraBinary, FakeProvider};

fn cloud(fixture: &Fixture, dir: &TempDir) -> Arc<CloudHub> {
    CloudHub::new(
        aura_config::CloudConfig::defaults(),
        fixture.store.clone(),
        dir.path().to_path_buf(),
        Arc::new(FakeProvider::new()),
        AuraBinary::Installed,
    )
    .unwrap()
}

async fn until(commands: &mut mpsc::Receiver<UiCommand>, wanted: impl Fn(&UiCommand) -> bool) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(command) = commands.recv().await {
            if wanted(&command) {
                return;
            }
        }
        panic!("the UI closed before the command arrived");
    })
    .await
    .expect("the loop must answer while cloud startup waits");
}

async fn switch_during_reconnection(
    fixture: &Fixture,
    events: &mpsc::Sender<UiEvent>,
    commands: &mut mpsc::Receiver<UiCommand>,
    release: tokio::sync::oneshot::Sender<()>,
    quit: &CancellationToken,
) {
    events
        .send(UiEvent::SelectAgent(fixture.second.to_hex()))
        .await
        .unwrap();
    until(commands, |c| matches!(c, UiCommand::ForAgent { agent_id, command }
        if agent_id == &fixture.second.to_hex() && matches!(**command, UiCommand::LoadConversation(_)))).await;
    // The fake provider found no machine: this agent may run locally
    // only once the connection's result has been installed.
    assert!(!fixture.hub.is_running(fixture.second));
    subagents::lock(&fixture.hub.cloud_members).remove(&fixture.second);
    // StartupDone is independent of the still-blocked connection. The
    // test finishes the connection explicitly after the loop returns.
    until(commands, |c| matches!(c, UiCommand::StartupDone)).await;
    drop(release);
    quit.cancel();
}

#[tokio::test]
async fn chat_switches_and_cloud_work_waits_until_reconnection_finishes() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (events, rx) = mpsc::channel(8);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, rx, &quit);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let (release, held) = tokio::sync::oneshot::channel::<()>();
    state.cloud.connect_for_test(
        cloud(&fixture, &dir),
        tokio::spawn(async {
            let _ = held.await;
        }),
    );
    subagents::lock(&fixture.hub.cloud_members).insert(fixture.second);
    handle_ui_event(
        &mut state,
        message(fixture.second, "slow after reconnection", true),
        &links,
    )
    .await;
    assert_eq!(state.queued.len(fixture.second), 1);
    tokio::time::timeout(
        Duration::from_secs(1),
        start_next(&mut state, fixture.second),
    )
    .await
    .unwrap();
    assert_eq!(
        state.queued.len(fixture.second),
        1,
        "a waiting queue is left alone"
    );
    assert!(
        !fixture.hub.is_running(fixture.second),
        "never run cloud work here during reconnect"
    );
    let _ = drain(&mut commands);
    let user = switch_during_reconnection(&fixture, &events, &mut commands, release, &quit);
    let mut startup = Startup::new(Resume::default());
    tokio::join!(run::run_loop(&mut state, &mut inbox, &mut startup), user);
    assert!(!state.cloud.connecting());
    assert_eq!(state.queued.len(fixture.second), 0);
    assert!(
        fixture.hub.is_running(fixture.second),
        "queued work starts after reconnect"
    );
}

#[tokio::test]
async fn quitting_cancels_a_pending_cloud_reconnection() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (mut release, held) = tokio::sync::oneshot::channel::<()>();
    let mut state = cloud::CloudState::default();
    state.connect_for_test(
        cloud(&fixture, &dir),
        tokio::spawn(async {
            let _ = held.await;
        }),
    );
    assert!(state.connecting());
    drop(state);
    tokio::time::timeout(Duration::from_secs(5), release.closed())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_second_restart_during_cloud_recovery_keeps_interrupted_turns() {
    use crate::event_loop::cloud::follow::mark_running;
    use crate::event_loop::inbox as owed;
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    mark_running(&state, fixture.first, true);
    owed::save_now(&state).await;
    mark_running(&state, fixture.first, false);
    state.hub.inbox.forget_all();

    let _pending = owed::restore_saved(&mut state).await;
    // A chat switch or quit saves before cloud recovery finishes.
    owed::save_now(&state).await;
    let path = subagents::lock(&state.hub.registry)
        .data_dir()
        .join(owed::SAVED_FILE);
    let saved = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
    };
    assert_eq!(saved()["running"][0]["agent"], fixture.first.to_hex());
    state.hub.inbox.forget_all();
    let restored = owed::restore_saved(&mut state).await;
    owed::resume_saved(&mut state, restored).await;
    owed::save_now(&state).await;
    assert_eq!(
        saved()["running"],
        serde_json::json!([]),
        "cleared after resuming"
    );
}

#[tokio::test]
async fn reconnection_after_startup_starts_waiting_work() {
    use crate::event_loop::turns::{Prompt, Work};
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state
        .cloud
        .connect_for_test(cloud(&fixture, &dir), tokio::spawn(async {}));
    subagents::lock(&fixture.hub.cloud_members).insert(fixture.second);
    let work = Work::Prompt {
        prompt: Prompt::typed("slow queued turn".into(), Vec::new()),
        shown: true,
    };
    assert!(cloud::submit(&mut state, fixture.second, work)
        .await
        .is_none());
    assert_eq!(state.queued.len(fixture.second), 1);
    subagents::lock(&fixture.hub.cloud_members).remove(&fixture.second);
    let connected = state.cloud.connected().await;
    cloud::finish_connection(&mut state, connected, false).await;
    assert_eq!(state.queued.len(fixture.second), 0);
    assert!(fixture.hub.is_running(fixture.second));
}
