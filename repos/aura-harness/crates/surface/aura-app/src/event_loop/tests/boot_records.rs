//! A boot's records, as the boot journal keeps them, name who it was for
//! (the agent, its project and its channel) and say how it went.

use super::inbox::{channel_with_member, code};
use super::*;
use aura_engine_cloud::boot::{BootEvent, BootStage, StageState};
use serde_json::json;

#[tokio::test]
async fn a_members_failed_start_is_recorded_with_its_channel_project_and_stages() {
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let (hub, member) = (&fixture.hub, fixture.second);
    let project = super::subagents::lock(&hub.registry)
        .project_of(member)
        .map(|project| (project.id.clone(), project.name()))
        .expect("the member's project");
    let events = vec![
        BootEvent::Plan(vec![BootStage::Connect, BootStage::Snapshot]),
        BootEvent::Stage {
            stage: BootStage::Connect,
            state: StageState::Done { ms: 120 },
        },
        BootEvent::Stage {
            stage: BootStage::Snapshot,
            state: StageState::Failed("the build failed".into()),
        },
    ];
    let why = "Could not start on a cloud machine: the build failed";
    let id = cloud::fail_start_events(hub, member, events, why).await;

    let written = crate::app_log::journal::written(&id);
    let [begin, end] = written.as_slice() else {
        panic!("a begin and an end record: {written:?}");
    };
    for record in [begin, end] {
        assert_eq!(record["kind"], "start");
        assert_eq!(record["cause"], "work");
        assert_eq!(record["agent"]["id"], member.to_hex());
        assert_eq!(record["agent"]["name"], "Second");
        assert_eq!(record["agent"]["code"], code(&fixture, member));
        assert_eq!(
            record["project"],
            json!({"id": project.0, "name": project.1})
        );
        assert_eq!(record["channel"]["slug"], "site");
        assert_eq!(record["channel"]["title"], "Website relaunch");
    }
    assert_eq!((&end["ok"], &end["summary"]), (&json!(false), &json!(why)));
    assert_eq!(
        end["failed"],
        json!({"stage": "snapshot", "error": "the build failed"})
    );
    assert_eq!(end["stages"][0]["stage"], "connect");
    assert_eq!(end["stages"][0]["ms"], 120);
}

#[tokio::test]
async fn desktop_runner_switch_reports_the_real_queue_check_in_one_coordinator_console() {
    let (fixture, mut commands) = fixture();
    let channel = channels::create_channel(
        &fixture.hub,
        aura_store_db::NewChannel {
            slug: "queue-display".into(),
            title: "Runner test".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let request = UiEvent::SwitchMergeRunner {
        channel_id: channel.id,
        requested: Some(true),
        stop_running: false,
    };
    handle_ui_event(&mut state, request, &links).await;
    let id = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        runner_console(&mut commands, &channel.coordinator.to_hex()),
    )
    .await
    .expect("runner console never finished");
    let journal = crate::app_log::journal::written(&id);
    assert_eq!(journal.len(), 2);
    assert_eq!(journal[1]["kind"], "merge_runner");
    assert_eq!(journal[1]["cause"], "user");
    assert_eq!(journal[1]["failed"]["stage"], "check_placement");
}

async fn runner_console(
    commands: &mut tokio::sync::mpsc::Receiver<UiCommand>,
    coordinator: &str,
) -> String {
    use aura_ui::events::{BootStageState, BootUpdate};

    let mut begun = None;
    let mut running = false;
    let mut failed = false;
    loop {
        let UiCommand::ForAgent { agent_id, command } = commands
            .recv()
            .await
            .expect("desktop command stream closed")
        else {
            continue;
        };
        let UiCommand::Boot { id, update } = *command else {
            continue;
        };
        assert_eq!(agent_id, coordinator);
        if let Some(expected) = &begun {
            assert_eq!(&id, expected);
        }
        match update {
            BootUpdate::Begin { title } => {
                assert!(title.contains("merge runner"));
                assert!(begun.replace(id).is_none());
            }
            BootUpdate::Stage { key, state, .. } => {
                assert!(begun.is_some());
                assert_eq!(key, "check_placement");
                match state {
                    BootStageState::Running => running = true,
                    BootStageState::Failed(_) if running => failed = true,
                    _ => panic!("No queue is open in this fixture"),
                }
            }
            BootUpdate::End { ok, summary } => {
                assert!(!ok && failed);
                assert!(summary.contains("no open merge queue"));
                break id;
            }
            _ => {}
        }
    }
}
