//! An unavailable provider is not evidence that a machine is gone.

use super::reconnects::{mark, place_on};
use super::*;
use crate::{MachineStatus, VmProvider};
use std::time::Duration;

#[tokio::test(start_paused = true)]
async fn startup_keeps_cloud_placements_and_turns_until_the_provider_recovers() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::new([1; 32]);
    place_on(
        &hub,
        &fake,
        agent,
        "kept-machine",
        MachineStatus::Hibernated,
    )
    .await;
    hub.mark_turn(agent, mark("unfinished"));
    // A restarted hub has persisted placements but no warm fleet entries.
    hub.fleet.detach(&agent.to_hex());
    fake.refuse("GetVm");
    let starting = Arc::clone(&hub);
    let task = tokio::spawn(async move { starting.start(&HashSet::from([agent.to_hex()])).await });
    tokio::task::yield_now().await;
    assert!(!task.is_finished());
    assert!(hub.is_placed(agent));
    assert_eq!(hub.unfinished_turns()[0].1.run_id, "unfinished");
    hub.save_placements();
    assert!(crate::hub::saved_cloud_agents(&hub.home).contains(&agent));
    assert!(
        fake.calls_matching("List(").is_empty(),
        "no orphan sweep during an outage"
    );

    fake.allow("GetVm");
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert!(hub.is_placed(agent));
    assert!(hub.fleet.view(&agent.to_hex()).is_some());
    assert_eq!(hub.unfinished_turns()[0].1.run_id, "unfinished");
    hub.shutdown();
}

#[tokio::test(start_paused = true)]
async fn shutdown_ends_startup_while_the_provider_is_unavailable() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::new([1; 32]);
    place_on(
        &hub,
        &fake,
        agent,
        "kept-machine",
        MachineStatus::Hibernated,
    )
    .await;
    hub.fleet.detach(&agent.to_hex());
    fake.refuse("GetVm");
    let starting = Arc::clone(&hub);
    let task = tokio::spawn(async move { starting.start(&HashSet::from([agent.to_hex()])).await });
    tokio::task::yield_now().await;
    assert!(!task.is_finished());
    hub.shutdown();
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
    assert!(hub.is_placed(agent));
}

#[tokio::test]
async fn a_confirmed_missing_machine_can_still_return_to_local() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::new([1; 32]);
    place_on(
        &hub,
        &fake,
        agent,
        "gone-machine",
        MachineStatus::Hibernated,
    )
    .await;
    hub.fleet.detach(&agent.to_hex());
    fake.destroy("gone-machine").await.unwrap();
    hub.start(&HashSet::from([agent.to_hex()])).await;
    assert!(!hub.is_placed(agent));
    hub.shutdown();
}
