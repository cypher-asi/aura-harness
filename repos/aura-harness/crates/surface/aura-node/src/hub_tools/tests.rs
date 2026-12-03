use std::sync::Arc;
use std::time::Duration;

use aura_core_protocol::cloud::{
    HubTool, IntegrationResult, MeshFrame, INTEGRATION_CALLS_SINCE, MAX_CALL_ARGS_BYTES,
};
use aura_core_types::AgentId;
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use serde_json::json;
use tokio::sync::mpsc;

use super::{HubCalls, HubIntegrationTool, DROPPED, NO_LINK};

const TOOL: Duration = Duration::from_secs(45);

/// `calls` linked to a hub that said `protocol`; the hub's view of the
/// socket.
fn linked(calls: &HubCalls, protocol: u32) -> mpsc::UnboundedReceiver<MeshFrame> {
    let (tx, rx) = mpsc::unbounded_channel();
    calls.attach(tx.clone());
    calls.hub_said(&tx, protocol);
    rx
}

/// The call the hub got.
async fn sent_call(rx: &mut mpsc::UnboundedReceiver<MeshFrame>) -> (u64, String, String) {
    match rx.recv().await {
        Some(MeshFrame::IntegrationCall(call)) => (call.call_id, call.agent, call.tool),
        other => panic!("expected an integration call, got {other:?}"),
    }
}

#[tokio::test]
async fn a_call_goes_up_the_socket_and_its_answer_comes_back() {
    let calls = Arc::new(HubCalls::new());
    let mut hub = linked(&calls, INTEGRATION_CALLS_SINCE);
    let caller = Arc::clone(&calls);
    let call = tokio::spawn(async move {
        caller
            .call("aa", "runpod_list_pods", json!({"limit": 1}), TOOL)
            .await
    });
    let (call_id, agent, tool) = sent_call(&mut hub).await;
    assert_eq!((agent.as_str(), tool.as_str()), ("aa", "runpod_list_pods"));
    calls.answered(IntegrationResult::done(call_id, json!({"pods": []})));
    assert_eq!(call.await.unwrap(), Ok(json!({"pods": []})));
    assert_eq!(calls.waiting(), 0);
}

#[tokio::test]
async fn the_hubs_error_is_the_calls_error() {
    let calls = Arc::new(HubCalls::new());
    let mut hub = linked(&calls, INTEGRATION_CALLS_SINCE);
    let caller = Arc::clone(&calls);
    let call = tokio::spawn(async move { caller.call("aa", "t", json!({}), TOOL).await });
    let (call_id, ..) = sent_call(&mut hub).await;
    calls.answered(IntegrationResult::failed(call_id, "access denied"));
    assert_eq!(call.await.unwrap(), Err("access denied".to_string()));
}

#[tokio::test]
async fn an_older_hub_is_refused_at_once() {
    let calls = HubCalls::new();
    let mut hub = linked(&calls, 1);
    let why = calls.call("aa", "t", json!({}), TOOL).await.unwrap_err();
    assert!(why.contains("the app is older"), "{why}");
    assert!(hub.try_recv().is_err(), "nothing was sent");
}

#[tokio::test(start_paused = true)]
async fn without_a_link_the_call_fails_clearly() {
    let calls = HubCalls::new();
    let why = calls.call("aa", "t", json!({}), TOOL).await.unwrap_err();
    assert_eq!(why, NO_LINK);
}

#[tokio::test(start_paused = true)]
async fn a_socket_without_a_hello_yet_counts_as_no_link() {
    let calls = HubCalls::new();
    let (tx, _hub) = mpsc::unbounded_channel();
    calls.attach(tx);
    let why = calls.call("aa", "t", json!({}), TOOL).await.unwrap_err();
    assert_eq!(why, NO_LINK);
}

#[tokio::test]
async fn a_call_waits_for_the_hub_to_say_hello() {
    let calls = Arc::new(HubCalls::new());
    let (tx, mut hub) = mpsc::unbounded_channel();
    calls.attach(tx.clone());
    let caller = Arc::clone(&calls);
    let call = tokio::spawn(async move { caller.call("aa", "t", json!({}), TOOL).await });
    tokio::task::yield_now().await;
    calls.hub_said(&tx, INTEGRATION_CALLS_SINCE);
    let (call_id, ..) = sent_call(&mut hub).await;
    calls.answered(IntegrationResult::done(call_id, json!(1)));
    assert_eq!(call.await.unwrap(), Ok(json!(1)));
}

#[tokio::test]
async fn a_dropped_socket_fails_the_calls_waiting_and_never_resends_them() {
    let calls = Arc::new(HubCalls::new());
    let (tx, mut hub) = mpsc::unbounded_channel();
    calls.attach(tx.clone());
    calls.hub_said(&tx, INTEGRATION_CALLS_SINCE);
    let caller = Arc::clone(&calls);
    let call = tokio::spawn(async move { caller.call("aa", "t", json!({}), TOOL).await });
    let _ = sent_call(&mut hub).await;
    calls.detach(&tx);
    assert_eq!(call.await.unwrap(), Err(DROPPED.to_string()));
    let mut next = linked(&calls, INTEGRATION_CALLS_SINCE);
    assert!(next.try_recv().is_err(), "the call isn't sent again");
}

#[tokio::test]
async fn closing_an_older_socket_leaves_the_current_one() {
    let calls = HubCalls::new();
    let (old, _old_hub) = mpsc::unbounded_channel();
    calls.attach(old.clone());
    let mut hub = linked(&calls, INTEGRATION_CALLS_SINCE);
    calls.detach(&old);
    let call = calls.call("aa", "t", json!({}), TOOL);
    tokio::pin!(call);
    tokio::select! {
        _ = &mut call => panic!("the call ended before the hub answered"),
        frame = hub.recv() => assert!(matches!(frame, Some(MeshFrame::IntegrationCall(_)))),
    }
}

#[tokio::test(start_paused = true)]
async fn a_hub_that_never_answers_times_the_call_out() {
    let calls = HubCalls::new();
    let _hub = linked(&calls, INTEGRATION_CALLS_SINCE);
    let why = calls
        .call("aa", "t", json!({}), Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(why.contains("didn't answer within 16s"), "{why}");
    assert_eq!(calls.waiting(), 0);
}

#[tokio::test]
async fn a_late_answer_is_dropped() {
    let calls = HubCalls::new();
    calls.answered(IntegrationResult::done(99, json!(null)));
    assert_eq!(calls.waiting(), 0);
}

#[tokio::test]
async fn oversized_arguments_are_refused_before_sending() {
    let calls = HubCalls::new();
    let mut hub = linked(&calls, INTEGRATION_CALLS_SINCE);
    let big = json!({ "text": "x".repeat(MAX_CALL_ARGS_BYTES) });
    let why = calls.call("aa", "t", big, TOOL).await.unwrap_err();
    assert!(why.contains("at most"), "{why}");
    assert!(hub.try_recv().is_err());
}

fn spec() -> HubTool {
    HubTool {
        name: "runpod_list_pods".to_string(),
        description: "Runpod integration: list pods".to_string(),
        input_schema: json!({"type": "object"}),
        read_only: true,
        timeout_ms: 45_000,
        node_transfer: None,
    }
}

#[tokio::test]
async fn the_tool_calls_for_its_own_agent_only() {
    let calls = Arc::new(HubCalls::new());
    let mut hub = linked(&calls, INTEGRATION_CALLS_SINCE);
    let agent = AgentId::new([1; 32]);
    let tool = HubIntegrationTool::new(Arc::clone(&calls), spec(), agent);
    assert_eq!(tool.definition().name, "runpod_list_pods");

    let dir = tempfile::tempdir().unwrap();
    let context = |caller: AgentId| {
        let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
        ctx.caller_agent_id = Some(caller);
        ctx
    };
    let other = context(AgentId::new([2; 32]));
    assert!(tool.execute(&other, json!({})).await.is_err());
    assert!(
        hub.try_recv().is_err(),
        "nothing was sent for another agent"
    );

    let answering = Arc::clone(&calls);
    let answer = tokio::spawn(async move {
        let (call_id, agent, _) = sent_call(&mut hub).await;
        answering.answered(IntegrationResult::done(call_id, json!({"pods": 2})));
        agent
    });
    let own = context(agent);
    let result = tool.execute(&own, json!({})).await.unwrap();
    assert_eq!(answer.await.unwrap(), agent.to_hex());
    assert!(String::from_utf8_lossy(&result.stdout).contains("\"pods\":2"));
}
