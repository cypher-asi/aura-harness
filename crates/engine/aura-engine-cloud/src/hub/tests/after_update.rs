//! A turn on a node just updated waits for the restarted node before it
//! asks it anything, the wait shown on its console.

use super::updates::old_node_and_a_build;
use super::*;
use crate::{BootEvent, BootStage};

#[tokio::test]
async fn an_updated_node_is_waited_for_before_the_turn_asks_it_anything() {
    let (hub, _fake, _dir, agent, installed, _said) = old_node_and_a_build().await;
    let (boot, mut rx) = BootReporter::channel();
    hub.current_node(&agent.to_hex(), &boot)
        .await
        .expect("a node to run the turn on");
    drop(boot);
    assert!(installed.load(std::sync::atomic::Ordering::SeqCst));
    let mut waited = false;
    while let Ok(event) = rx.try_recv() {
        if let BootEvent::Waiting {
            stage: BootStage::Reclaim,
            what: Some(what),
            ..
        } = event
        {
            waited |= what.contains("restarted node to answer");
        }
    }
    assert!(waited, "the wait for the restarted node shows");
}
