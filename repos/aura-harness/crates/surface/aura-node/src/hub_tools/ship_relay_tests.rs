//! `git_ship`'s relay on a cloud node: the ask goes up the hub socket,
//! and the ship gets the hub's answer or the reason there is none.

use std::sync::Arc;

use aura_core_protocol::cloud::{
    IntegrationResult, MeshFrame, INTEGRATION_CALLS_SINCE, SHIP_HOME_CALL,
};
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::ShipRelay;
use serde_json::json;
use tokio::sync::mpsc;

use super::{HubCalls, HubShipRelay, NO_LINK};

const BRANCH: &str = "aura/fix-rus1";
const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

/// `calls` linked to a current hub; the hub's view of the socket.
fn linked(calls: &HubCalls) -> mpsc::UnboundedReceiver<MeshFrame> {
    let (tx, rx) = mpsc::unbounded_channel();
    calls.attach(tx.clone());
    calls.hub_said(&tx, INTEGRATION_CALLS_SINCE);
    rx
}

/// A ship of [`BRANCH`] at [`HEAD`] by `agent`, asked of the hub; the
/// call the hub got, and the ship still waiting for its answer.
async fn asked(
    calls: &Arc<HubCalls>,
    hub: &mut mpsc::UnboundedReceiver<MeshFrame>,
    agent: AgentId,
) -> (u64, tokio::task::JoinHandle<Result<Option<String>, String>>) {
    let relay = HubShipRelay::new(Arc::clone(calls), agent);
    let ship = tokio::spawn(async move { relay.publish(BRANCH, HEAD).await });
    let Some(MeshFrame::IntegrationCall(call)) = hub.recv().await else {
        panic!("expected the ship's call");
    };
    assert_eq!(call.tool, SHIP_HOME_CALL);
    assert_eq!(call.agent, agent.to_hex(), "for the machine's own agent");
    assert_eq!(call.args, json!({"branch": BRANCH, "head": HEAD}));
    (call.call_id, ship)
}

#[tokio::test]
async fn a_ship_asks_the_hub_and_gets_the_remote_it_published_to() {
    let calls = Arc::new(HubCalls::new());
    let mut hub = linked(&calls);
    let agent = AgentId::new([4; 32]);
    let (call_id, ship) = asked(&calls, &mut hub, agent).await;
    calls.answered(IntegrationResult::done(
        call_id,
        json!({"remote": "origin"}),
    ));
    assert_eq!(ship.await.unwrap(), Ok(Some("origin".to_string())));

    // A project without a remote keeps the commit for a local landing.
    let (call_id, ship) = asked(&calls, &mut hub, agent).await;
    calls.answered(IntegrationResult::done(call_id, json!({"remote": null})));
    assert_eq!(ship.await.unwrap(), Ok(None));
}

#[tokio::test]
async fn a_ship_the_hub_refuses_or_does_not_know_fails_with_what_it_said() {
    let calls = Arc::new(HubCalls::new());
    let mut hub = linked(&calls);
    let agent = AgentId::new([4; 32]);
    // An app from before the call answers it as a tool it doesn't have.
    for said in [
        "could not publish aura/fix-rus1: not authorized",
        "unknown tool",
    ] {
        let (call_id, ship) = asked(&calls, &mut hub, agent).await;
        calls.answered(IntegrationResult::failed(call_id, said));
        assert_eq!(ship.await.unwrap(), Err(said.to_string()));
    }
    // An answer that names no remote field at all is no success.
    let (call_id, ship) = asked(&calls, &mut hub, agent).await;
    calls.answered(IntegrationResult::done(call_id, json!("ok")));
    let why = ship.await.unwrap().unwrap_err();
    assert!(why.contains("could not be read"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_ship_with_the_app_closed_fails_instead_of_queueing() {
    let calls = Arc::new(HubCalls::new());
    let relay = HubShipRelay::new(calls, AgentId::new([4; 32]));
    assert_eq!(relay.publish(BRANCH, HEAD).await, Err(NO_LINK.to_string()));
}

#[tokio::test]
async fn the_newest_target_is_asked_of_the_hub_and_an_older_app_says_it_cannot() {
    use aura_core_protocol::cloud::TARGET_HOME_CALL;
    let calls = Arc::new(HubCalls::new());
    let mut hub = linked(&calls);
    let agent = AgentId::new([4; 32]);
    let tip = "89abcdef0123456789abcdef0123456789abcdef";
    for answer in [Ok(json!({"tip": tip, "commits": 2})), Err("unknown tool")] {
        let relay = HubShipRelay::new(Arc::clone(&calls), agent);
        let asked = tokio::spawn(async move { relay.latest_target("main", HEAD).await });
        let Some(MeshFrame::IntegrationCall(call)) = hub.recv().await else {
            panic!("expected the target's call");
        };
        assert_eq!(call.tool, TARGET_HOME_CALL);
        assert_eq!(call.args, json!({"target": "main", "have": HEAD}));
        let expected = match answer {
            Ok(sent) => {
                calls.answered(IntegrationResult::done(call.call_id, sent));
                Ok(Some(tip.to_string()))
            }
            Err(said) => {
                calls.answered(IntegrationResult::failed(call.call_id, said));
                Err(said.to_string())
            }
        };
        assert_eq!(asked.await.unwrap(), expected);
    }
}
