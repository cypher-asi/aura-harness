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
