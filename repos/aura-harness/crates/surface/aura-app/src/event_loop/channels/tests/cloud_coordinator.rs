//! What a turn on a coordinator's VM actually receives from the hub.
use super::super::surface::ChannelHubTools;
use super::super::*;
use super::support::{add_member, new_channel, new_channel_in};
use super::surface::placed_cloud;
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::tests::support::open_project;
use aura_engine_cloud::hub::HubIntegrations;
use serde_json::json;

#[tokio::test]
async fn cloud_coordinator_starts_a_cloud_member_and_follows_up_by_code() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let dir = tempfile::tempdir().unwrap();
    let (project, _) = open_project(hub, dir.path());
    let channel = create_channel(hub, new_channel_in("site", &project))
        .await
        .unwrap();
    let caller = channel.coordinator.to_hex();
    let (cloud, _) = placed_cloud(&fixture, &caller, dir.path());
    let tools = Arc::new(ChannelHubTools::new(hub, Arc::downgrade(&cloud)));
    cloud.set_app_tools(tools.clone());
    let ask = hub.cloud_turn(channel.coordinator);
    let specs = cloud.integration_tools(&caller, &ask.tools_off);
    check_specs(&specs);
    let args = json!({"agent":"reviewer","placement":"cloud","prompt":"Review the footer."});
    let receipt = tools.call(&caller, "assign", args).await.unwrap();
    let code = aura_exec_tools::todo::assigned_member(receipt.as_str().unwrap()).unwrap();
    let starts = lock(&hub.cloud_starts).clone();
    assert_eq!(starts.len(), 1);
    let member = *starts.iter().next().unwrap();
    assert!(lock(&hub.cloud_members).contains(&member));
    assert!(member_ids(hub, &channel.id)
        .await
        .unwrap()
        .contains(&member));
    lock(&hub.cloud_starts).clear();
    let args = json!({"to":code,"prompt":"Include the mobile layout."});
    tools.call(&caller, "assign", args).await.unwrap();
    assert!(lock(&hub.cloud_starts).is_empty());
    let tasks = tools
        .call(&caller, "channel_tasks", json!({}))
        .await
        .unwrap();
    assert!(tasks.is_object());
}

#[tokio::test]
async fn cloud_coordinator_cannot_cross_channels_or_switch_the_runner() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let site = create_channel(hub, new_channel("site")).await.unwrap();
    let other = create_channel(hub, new_channel("other")).await.unwrap();
    let outsider = add_member(&fixture, other.coordinator, "reviewer").to_hex();
    let caller = site.coordinator.to_hex();
    let dir = tempfile::tempdir().unwrap();
    let (cloud, _) = placed_cloud(&fixture, &caller, dir.path());
    let tools = ChannelHubTools::new(hub, Arc::downgrade(&cloud));
    let args = json!({"caller":other.coordinator.to_hex(),"to":outsider,"prompt":"Check."});
    assert!(tools.call(&caller, "assign", args).await.is_err());
    let args = json!({"action":"stop","members":[outsider]});
    let reply = tools.call(&caller, "manage_members", args).await.unwrap();
    assert!(reply["results"]
        .to_string()
        .contains("no member of your channel"));
    for args in [
        json!({"cloud":true}),
        json!({"cloud":false}),
        json!({"channel":"other"}),
    ] {
        assert!(tools
            .call(&caller, "queue_runner", args)
            .await
            .unwrap_err()
            .contains("controlling desktop"));
    }
    let mut permissions = hub.permissions_of(site.coordinator);
    permissions.mode = aura_ui::PermissionMode::ReadOnly;
    hub.set_permissions(site.coordinator, permissions);
    let specs = tools.tools_for(&caller);
    assert!(!specs
        .iter()
        .any(|t| matches!(t.name.as_str(), "assign" | "manage_members")));
    assert!(specs.iter().any(|t| t.name == "queue_status"));
    let args = json!({"agent":"reviewer","prompt":"Check."});
    assert!(tools.call(&caller, "assign", args).await.is_err());
    assert!(tools
        .call(&other.coordinator.to_hex(), "channel_tasks", json!({}))
        .await
        .is_err());
}

#[tokio::test]
async fn a_placed_worker_cannot_invoke_coordinator_tools() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let site = create_channel(hub, new_channel("site")).await.unwrap();
    let member = add_member(&fixture, site.coordinator, "reviewer").to_hex();
    let dir = tempfile::tempdir().unwrap();
    let (cloud, _) = placed_cloud(&fixture, &member, dir.path());
    let tools = ChannelHubTools::new(hub, Arc::downgrade(&cloud));
    for name in ["assign", "channel_tasks", "manage_members", "queue_runner"] {
        assert!(!tools.tools_for(&member).iter().any(|t| t.name == name));
        assert!(tools.call(&member, name, json!({})).await.is_err());
    }
}

fn check_specs(specs: &[aura_core_protocol::cloud::HubTool]) {
    for name in [
        "assign",
        "manage_members",
        "channel_tasks",
        "cloud_status",
        "member_log",
        "queue_runner",
        "queue_status",
        "unsaved_work",
    ] {
        let spec = specs
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(spec.read_only, !matches!(name, "assign" | "manage_members"));
    }
    assert!(!specs.iter().any(|t| matches!(
        t.name.as_str(),
        "local_git" | "cloud_replace" | "queue_release_lease"
    )));
}

#[tokio::test]
async fn cloud_management_reaches_the_member_desk_as_the_bound_coordinator() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let site = create_channel(hub, new_channel("site")).await.unwrap();
    let member = add_member(&fixture, site.coordinator, "reviewer");
    let caller = site.coordinator.to_hex();
    let dir = tempfile::tempdir().unwrap();
    let (cloud, _) = placed_cloud(&fixture, &caller, dir.path());
    let tools = ChannelHubTools::new(hub, Arc::downgrade(&cloud));
    let mut desk = hub.coordinated.members.take_asks().unwrap();
    let args = json!({"action":"retry","members":[member.to_hex()]});
    let receive = async {
        let ask = desk.recv().await.unwrap();
        assert_eq!(ask.by, site.coordinator);
        assert_eq!(ask.members, [member]);
        assert_eq!(ask.action.as_str(), "retry");
        ask.reply.send(vec![Ok("retried".to_string())]).unwrap();
    };
    let run = async { tokio::join!(receive, tools.call(&caller, "manage_members", args)) };
    let (_, result) = tokio::time::timeout(std::time::Duration::from_secs(5), run)
        .await
        .unwrap();
    assert_eq!(result.unwrap()["action"], "retry");
}
