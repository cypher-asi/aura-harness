use super::*;
use aura_engine_cloud::{hub::CloudHub, snapshots::AuraBinary, BootReporter, FakeProvider};
use aura_ui::host::HostAction;

fn cloud(fixture: &Fixture, dir: &TempDir, foreign: bool) -> (Arc<CloudHub>, FakeProvider) {
    let mut row = serde_json::json!({
        "zns": "0://member", "name": "member", "project": "p1",
        "project_dir": dir.path(), "machine": "unreachable",
    });
    row["children"] = serde_json::json!([fixture.first.to_hex()]);
    if foreign {
        row["owner"] = serde_json::json!({"kind": "zid", "user_id": "someone-else"});
    }
    std::fs::write(
        dir.path().join("placements.json"),
        serde_json::json!({
            "agents": { fixture.second.to_hex(): row }, "install": "test",
        })
        .to_string(),
    )
    .unwrap();
    let fake = FakeProvider::new();
    fake.refuse("GetVm");
    (provider_hub(fixture, dir, &fake), fake)
}

fn provider_hub(fixture: &Fixture, dir: &TempDir, fake: &FakeProvider) -> Arc<CloudHub> {
    CloudHub::new(
        aura_config::CloudConfig::defaults(),
        fixture.store.clone(),
        dir.path().to_path_buf(),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .unwrap()
}

#[tokio::test]
async fn local_fallback_works_during_startup_without_waiting_for_boxd() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (hub, fake) = cloud(&fixture, &dir, false);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    state.cloud.read_saved_from(dir.path());
    state
        .cloud
        .connect_for_test(hub.clone(), tokio::spawn(std::future::pending()));
    subagents::lock(&fixture.hub.cloud_members).insert(fixture.second);
    handle_ui_event(
        &mut state,
        message(fixture.second, "slow during outage", true),
        &links,
    )
    .await;
    assert_eq!(state.queued.len(fixture.second), 1);
    fixture
        .hub
        .recovery
        .hold_for_cloud_binary(fixture.second, "boxd outage");
    let agent = fixture.second.to_hex();
    cloud::handle_host_action(&mut state, &agent, HostAction::MoveAnyway).await;
    assert!(hub.is_placed(fixture.second), "first press only warns");
    tokio::time::timeout(
        Duration::from_secs(2),
        cloud::handle_host_action(&mut state, &agent, HostAction::MoveAnyway),
    )
    .await
    .unwrap();
    assert!(!hub.is_placed(fixture.second));
    assert!(!subagents::lock(&fixture.hub.cloud_members).contains(&fixture.second));
    assert!(
        fake.calls().is_empty(),
        "no provider lookup, checkpoint, destroy or hibernate"
    );
    assert!(state.cloud.runs_here(fixture.second).await);
    assert!(!fixture.hub.recovery.is_held(fixture.second));
    assert!(
        fixture.hub.is_running(fixture.second),
        "queued work now runs locally"
    );
    fixture.gate.add_permits(1);
    let connected = tokio::time::timeout(Duration::from_secs(1), state.cloud.connected())
        .await
        .unwrap();
    assert!(connected.is_some(), "startup can resume immediately");
}

#[tokio::test]
async fn local_fallback_cannot_take_another_owners_machine() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (hub, fake) = cloud(&fixture, &dir, true);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state
        .cloud
        .connect_for_test(hub.clone(), tokio::spawn(std::future::pending()));
    for _ in 0..2 {
        cloud::handle_host_action(&mut state, &fixture.second.to_hex(), HostAction::MoveAnyway)
            .await;
    }
    assert!(hub.is_placed(fixture.second));
    assert!(hub.offline_machines(fixture.second).is_empty());
    subagents::lock(&fixture.hub.cloud_members).insert(fixture.first);
    for _ in 0..2 {
        cloud::handle_host_action(&mut state, &fixture.first.to_hex(), HostAction::LocalAll).await;
    }
    assert_eq!(hub.machine_root(fixture.first), Some(fixture.second));
    assert!(subagents::lock(&fixture.hub.cloud_members).contains(&fixture.first));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn a_turn_on_a_machine_the_provider_refuses_runs_here_instead() {
    refused_placement(crate::hub_mode::HubMode::Local, Race::None).await;
}

#[tokio::test]
async fn a_cloud_hub_parks_a_refused_turn_without_starting_another_machine() {
    refused_placement(crate::hub_mode::HubMode::Cloud, Race::None).await;
}

#[tokio::test]
async fn a_refusal_handled_by_another_completion_keeps_the_original_assignment() {
    refused_placement(crate::hub_mode::HubMode::Cloud, Race::OtherCompletion).await;
}

#[tokio::test]
async fn a_message_after_placement_loss_waits_for_the_running_turn_to_end() {
    refused_placement(crate::hub_mode::HubMode::Cloud, Race::NewMessage).await;
}

#[tokio::test]
async fn a_stopped_turn_cannot_replay_its_prompt_after_placement_loss() {
    refused_placement(crate::hub_mode::HubMode::Cloud, Race::Stopped).await;
}

enum Race {
    None,
    OtherCompletion,
    NewMessage,
    Stopped,
}

fn refusing_hub(
    fixture: &Fixture,
    dir: &TempDir,
    member: AgentId,
) -> (Arc<CloudHub>, FakeProvider) {
    let row = serde_json::json!({
        "zns": "0://member", "name": "member", "project": "p1",
        "project_dir": dir.path(), "machine": "refused",
    });
    std::fs::write(
        dir.path().join("placements.json"),
        serde_json::json!({ "agents": { member.to_hex(): row }, "install": "test" }).to_string(),
    )
    .unwrap();
    let fake = FakeProvider::new();
    fake.deny_machine("refused");
    (provider_hub(fixture, dir, &fake), fake)
}

async fn refused_placement(mode: crate::hub_mode::HubMode, race: Race) {
    use crate::event_loop::turns::{Prompt, Work};
    let (fixture, _commands) = fixture();
    fixture.hub.set_hub_mode(mode);
    let dir = TempDir::new().unwrap();
    let member = fixture.second;
    let (hub, fake) = refusing_hub(&fixture, &dir, member);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
    subagents::lock(&fixture.hub.cloud_members).insert(member);
    let prompt = Prompt::typed("are you there?".into(), Vec::new());
    cloud::follow::mark_running_on(&state, member, prompt);
    subagents::lock(&fixture.hub.cloud_turns).insert(member);

    // What the turn's reconnect meets first.
    let refused = hub.wake(member, &BootReporter::none()).await.unwrap_err();
    assert!(state.cloud.node_writes(member));
    assert!(!state.cloud.runs_here(member).await);
    match race {
        Race::None => {}
        Race::Stopped => {
            handle_ui_event(&mut state, UiEvent::Cancel(member.to_hex()), &links).await;
        }
        Race::OtherCompletion => {
            // The provider reports all lost machines at once. Any agent's
            // completion can drain the refusal before this turn ends.
            cloud::handle_ended(&mut state, cloud::Ended::Restored(fixture.first)).await;
        }
        Race::NewMessage => {
            let next = Work::Prompt {
                prompt: Prompt::typed("one more thing".into(), Vec::new()),
                shown: true,
            };
            assert!(cloud::submit(&mut state, member, next).await.is_none());
            assert_eq!(state.queued.len(member), 1, "wait for the refused turn");
        }
    }
    let outcome = cloud::TurnOutcome {
        failure: Some(refused.to_string()),
        messages: None,
        said: None,
    };
    cloud::handle_ended(&mut state, cloud::Ended::Turn(member, Some(outcome))).await;

    assert!(!hub.is_placed(member));
    assert!(fake.calls_matching("Create").is_empty());
    assert!(fake.calls_matching("Destroy").is_empty());
    assert_after_refusal(&state, member, &race);
}

fn assert_after_refusal(state: &LoopState<'_>, member: AgentId, race: &Race) {
    use crate::event_loop::turns::Work;
    let hub = &state.hub;
    if matches!(race, Race::Stopped) {
        assert!(hub.inbox.is_stopped(member));
        assert!(!hub.inbox.take_interrupted(member));
        assert_eq!(state.queued.len(member), 0);
        return;
    }
    if hub.is_cloud_hub() {
        assert!(hub.recovery.manual_start_wait(member));
        assert!(hub.inbox.is_parked(member));
        assert!(subagents::lock(&hub.cloud_members).contains(&member));
        let queued: Vec<_> = state
            .queued
            .items()
            .into_iter()
            .filter_map(|(id, work)| match work {
                Work::Prompt { prompt, .. } if id == member => Some(prompt.text.as_str()),
                _ => None,
            })
            .collect();
        if matches!(race, Race::NewMessage) {
            assert_eq!(queued, ["are you there?", "one more thing"]);
        } else {
            assert_eq!(queued, ["are you there?"]);
        }
        assert!(!hub.is_running(member));
        return;
    }
    assert!(!hub.recovery.is_held(member), "held for a sign-in");
    assert!(!subagents::lock(&hub.cloud_members).contains(&member));
    assert!(hub.is_running(member), "the turn's prompt runs here");
}

#[tokio::test]
async fn startup_keeps_every_placed_agent_but_the_ones_the_registry_archived() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let unlisted = AgentId::new([7; 32]);
    let archived = fixture.second;
    let row = |machine: &str| {
        serde_json::json!({
            "zns": format!("0://{machine}"), "name": machine, "project": "p1",
            "project_dir": dir.path(), "machine": machine,
        })
    };
    std::fs::write(
        dir.path().join("placements.json"),
        serde_json::json!({
            "agents": { unlisted.to_hex(): row("unlisted"), archived.to_hex(): row("archived") },
            "install": "test",
        })
        .to_string(),
    )
    .unwrap();
    let hub = provider_hub(&fixture, &dir, &FakeProvider::new());
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    subagents::lock(&fixture.hub.registry)
        .archive(archived)
        .unwrap();

    let keep = cloud::kept_agents(&state, &hub);

    assert!(keep.contains(&fixture.first.to_hex()), "a live agent");
    assert!(
        keep.contains(&unlisted.to_hex()),
        "a placed agent the registry doesn't list yet"
    );
    assert!(!keep.contains(&archived.to_hex()), "an archived agent");
}

#[tokio::test]
async fn local_fallback_bulk_unblocks_owned_members() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (hub, fake) = cloud(&fixture, &dir, false);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state
        .cloud
        .connect_for_test(hub.clone(), tokio::spawn(std::future::pending()));
    for _ in 0..2 {
        cloud::handle_host_action(&mut state, &fixture.second.to_hex(), HostAction::LocalAll).await;
    }
    assert!(!hub.is_placed(fixture.second));
    assert!(fake.calls().is_empty());
    assert!(
        tokio::time::timeout(Duration::from_secs(1), state.cloud.connected())
            .await
            .unwrap()
            .is_some()
    );
}
