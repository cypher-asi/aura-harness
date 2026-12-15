use super::reconnects::{mark, place_on};
use super::*;
use crate::{MachineStatus, VmProvider};
use std::time::Duration;

#[tokio::test(start_paused = true)]
async fn offline_handback_survives_restart_and_preserves_the_machine() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::new([1; 32]);
    let child = AgentId::new([2; 32]);
    place_on(&hub, &fake, agent, "unreachable", MachineStatus::Hibernated).await;
    hub.placements
        .lock()
        .agents
        .get_mut(&agent.to_hex())
        .unwrap()
        .children
        .push(child.to_hex());
    hub.mark_turn(agent, mark("unfinished"));
    fake.refuse("GetVm");
    let before = fake.calls().len();
    assert_eq!(hub.use_local_copy(agent).await.unwrap(), vec![agent, child]);
    assert_eq!(
        fake.calls().len(),
        before,
        "handback needs no provider call"
    );
    assert!(!hub.is_placed(agent));
    assert!(hub.machine_root(child).is_none());
    assert!(hub.unfinished_turns().is_empty());
    assert!(hub.fallback_token(child).is_cancelled());
    let reopened = CloudHub::new(
        hub.config.clone(),
        hub.store.clone(),
        hub.home.clone(),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .unwrap();
    reopened.start(&HashSet::new()).await;
    assert!(!reopened.is_placed(agent));
    assert!(reopened.fallback_token(agent).is_cancelled());
    assert_eq!(reopened.offline_machines(agent)[0].name, "unreachable");
    assert!(fake.calls_matching("Destroy(").is_empty());
    fake.allow("GetVm");
    assert!(fake.get("unreachable").await.unwrap().is_some());
    reopened.shutdown();
}

#[tokio::test]
async fn offline_handback_refuses_a_competing_transfer_without_fencing_the_member() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    place_on(&hub, &fake, agent, "unreachable", MachineStatus::Hibernated).await;
    let moving = hub.begin_transfer(agent).expect("first move");
    let token = hub.fallback_token(agent);
    let before = fake.calls().len();

    let result = hub.use_local_copy(agent).await;
    assert!(
        matches!(result, Err(crate::CloudError::Io { context, .. }) if context == "placement transfer")
    );
    assert!(hub.is_placed(agent));
    assert!(!token.is_cancelled());
    drop(moving);

    assert_eq!(hub.use_local_copy(agent).await.unwrap(), vec![agent]);
    assert!(token.is_cancelled());
    assert_eq!(fake.calls().len(), before);
}

#[tokio::test(start_paused = true)]
async fn offline_handback_interrupts_startup_retries() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::new([1; 32]);
    place_on(&hub, &fake, agent, "unreachable", MachineStatus::Hibernated).await;
    fake.refuse("GetVm");
    let starting = Arc::clone(&hub);
    let task = tokio::spawn(async move { starting.start(&HashSet::from([agent.to_hex()])).await });
    tokio::task::yield_now().await;
    hub.use_local_copy(agent).await.unwrap();
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
    assert!(!hub.is_placed(agent));
    assert!(hub.fleet.view(&agent.to_hex()).is_none());
    hub.shutdown();
}

#[tokio::test]
async fn offline_handback_cancels_pending_reads_before_local_writes_begin() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::new([1; 32]);
    place_on(&hub, &fake, agent, "unreachable", MachineStatus::Hibernated).await;
    let reading = Arc::clone(&hub);
    let gate = hub.copy_gate(agent).lock_owned().await;
    let read = tokio::spawn(async move {
        let _gate = gate;
        reading
            .while_cloud::<()>(agent, std::future::pending())
            .await
    });
    tokio::time::timeout(Duration::from_secs(1), hub.use_local_copy(agent))
        .await
        .unwrap()
        .unwrap();
    assert!(read.await.unwrap().is_err());
    assert!(
        hub.while_cloud(agent, async { Ok(()) }).await.is_err(),
        "late replies stay fenced"
    );
}
