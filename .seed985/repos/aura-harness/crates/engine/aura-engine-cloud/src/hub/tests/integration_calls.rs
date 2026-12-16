//! Cloud agents' integration calls on the hub (C2): which tools a turn
//! offers, and calls answered on the agent's link.

use super::*;
use aura_core_protocol::cloud::{HubTool, IntegrationCall, IntegrationResult, MAX_CALL_ARGS_BYTES};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Integrations offering two tools and answering each call with its
/// arguments, or with `answer` when set.
#[derive(Default)]
struct Fake {
    answer: Option<serde_json::Value>,
    calls: AtomicUsize,
}

fn tool(name: &str) -> HubTool {
    HubTool {
        name: name.into(),
        description: "Runpod integration: d".into(),
        input_schema: serde_json::json!({"type": "object"}),
        read_only: true,
        timeout_ms: 45_000,
        node_transfer: None,
    }
}

#[async_trait::async_trait]
impl HubIntegrations for Fake {
    fn tools_for(&self, _agent: &str) -> Vec<HubTool> {
        vec![tool("runpod_list_pods"), tool("runpod_stop_pod")]
    }

    async fn call(
        &self,
        _agent: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if tool == "fails" {
            return Err("runpod refused: over the limit".into());
        }
        Ok(self.answer.clone().unwrap_or(args))
    }
}

/// A hub with `agent` placed by the local user and a link to its node,
/// whose frames come out of the receiver.
fn linked(
    agent: AgentId,
) -> (
    Arc<CloudHub>,
    mpsc::UnboundedReceiver<MeshFrame>,
    tempfile::TempDir,
) {
    let (hub, _fake, dir) = hub();
    let placed = PlacedAgent {
        zns: "0://scout".into(),
        name: "scout".into(),
        code: None,
        project: "p1".into(),
        project_dir: dir.path().to_path_buf(),
        machine: "aura-sc01-0101".into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    };
    hub.placements.lock().agents.insert(agent.to_hex(), placed);
    let (frames, rx) = mpsc::unbounded_channel();
    hub.links.lock().insert(
        agent.to_hex(),
        Link {
            frames,
            stop: CancellationToken::new(),
        },
    );
    (hub, rx, dir)
}

fn call(agent: AgentId, id: u64, tool: &str, args: serde_json::Value) -> IntegrationCall {
    IntegrationCall {
        call_id: id,
        agent: agent.to_hex(),
        tool: tool.into(),
        args,
    }
}

async fn answer(rx: &mut mpsc::UnboundedReceiver<MeshFrame>) -> IntegrationResult {
    match rx.recv().await {
        Some(MeshFrame::IntegrationResult(result)) => result,
        other => panic!("expected an integration result, got {other:?}"),
    }
}

#[test]
fn a_turn_offers_the_agents_tools_but_those_turned_off() {
    let agent = AgentId::new([5; 32]);
    let (hub, _rx, _dir) = linked(agent);
    assert!(
        hub.integration_tools(&agent.to_hex(), &[]).is_empty(),
        "none set yet"
    );
    hub.set_integrations(Arc::new(Fake::default()));
    let off = vec!["runpod_stop_pod".to_string()];
    let names: Vec<String> = hub
        .integration_tools(&agent.to_hex(), &off)
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(names, ["runpod_list_pods"]);
    let unplaced = AgentId::new([6; 32]).to_hex();
    assert!(hub.integration_tools(&unplaced, &[]).is_empty());
}

#[test]
fn another_users_agent_gets_no_tools() {
    let agent = AgentId::new([5; 32]);
    let (hub, _rx, _dir) = linked(agent);
    hub.set_integrations(Arc::new(Fake::default()));
    hub.placements
        .lock()
        .agents
        .get_mut(&agent.to_hex())
        .expect("placed")
        .owner = Some(bob());
    hub.set_current_owner(alice());
    assert!(hub.integration_tools(&agent.to_hex(), &[]).is_empty());
}

#[tokio::test]
async fn a_call_is_run_and_answered_on_its_link() {
    let agent = AgentId::new([5; 32]);
    let (hub, mut rx, _dir) = linked(agent);
    hub.set_integrations(Arc::new(Fake::default()));
    let args = serde_json::json!({"limit": 2});
    hub.take_integration_call(
        &agent.to_hex(),
        call(agent, 7, "runpod_list_pods", args.clone()),
    );
    let result = answer(&mut rx).await;
    assert_eq!((result.call_id, result.into_result()), (7, Ok(args)));

    hub.take_integration_call(
        &agent.to_hex(),
        call(agent, 8, "fails", serde_json::json!({})),
    );
    let failed = answer(&mut rx).await;
    assert_eq!(
        failed.error.as_deref(),
        Some("runpod refused: over the limit")
    );
}

#[tokio::test]
async fn a_call_for_another_agent_is_refused_without_running() {
    let agent = AgentId::new([5; 32]);
    let (hub, mut rx, _dir) = linked(agent);
    let fake = Arc::new(Fake::default());
    hub.set_integrations(Arc::clone(&fake) as Arc<dyn HubIntegrations>);
    let other = AgentId::new([6; 32]);
    hub.take_integration_call(
        &agent.to_hex(),
        call(other, 1, "runpod_list_pods", serde_json::json!({})),
    );
    let refused = answer(&mut rx).await;
    assert!(refused.error.unwrap().contains("its own agent"));
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn oversized_arguments_are_refused() {
    let agent = AgentId::new([5; 32]);
    let (hub, mut rx, _dir) = linked(agent);
    hub.set_integrations(Arc::new(Fake::default()));
    let big = serde_json::json!({ "text": "x".repeat(MAX_CALL_ARGS_BYTES) });
    hub.take_integration_call(&agent.to_hex(), call(agent, 1, "runpod_list_pods", big));
    assert!(answer(&mut rx).await.error.unwrap().contains("at most"));
}

#[tokio::test]
async fn an_oversized_result_comes_back_as_an_error() {
    let agent = AgentId::new([5; 32]);
    let (hub, mut rx, _dir) = linked(agent);
    let huge = serde_json::json!("x".repeat(aura_core_protocol::cloud::MAX_CALL_RESULT_BYTES));
    hub.set_integrations(Arc::new(Fake {
        answer: Some(huge),
        ..Fake::default()
    }));
    hub.take_integration_call(
        &agent.to_hex(),
        call(agent, 1, "runpod_list_pods", serde_json::json!({})),
    );
    assert!(answer(&mut rx)
        .await
        .error
        .unwrap()
        .contains("ask for less"));
}

#[tokio::test]
async fn without_integrations_a_call_says_so() {
    let agent = AgentId::new([5; 32]);
    let (hub, mut rx, _dir) = linked(agent);
    hub.take_integration_call(
        &agent.to_hex(),
        call(agent, 1, "runpod_list_pods", serde_json::json!({})),
    );
    let refused = answer(&mut rx).await;
    assert!(refused.error.unwrap().contains("no integrations"));
}

/// The app's own tools: one, answering every call with `"app"`.
struct AppTools;

#[async_trait::async_trait]
impl HubIntegrations for AppTools {
    fn tools_for(&self, _agent: &str) -> Vec<HubTool> {
        vec![tool("post_to_channel")]
    }

    async fn call(
        &self,
        _agent: &str,
        _tool: &str,
        _args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Ok(serde_json::json!("app"))
    }
}

#[test]
fn the_apps_own_tools_are_listed_beside_the_integrations() {
    let agent = AgentId::new([5; 32]);
    let (hub, _rx, _dir) = linked(agent);
    hub.set_app_tools(Arc::new(AppTools));
    let names = |hub: &CloudHub| -> Vec<String> {
        hub.integration_tools(&agent.to_hex(), &[])
            .into_iter()
            .map(|tool| tool.name)
            .collect()
    };
    assert_eq!(names(&hub), ["post_to_channel"], "without integrations too");
    hub.set_integrations(Arc::new(Fake::default()));
    assert_eq!(
        names(&hub),
        ["runpod_list_pods", "runpod_stop_pod", "post_to_channel"]
    );
}

#[tokio::test]
async fn a_call_runs_on_whichever_source_offers_its_tool() {
    let agent = AgentId::new([5; 32]);
    let (hub, mut rx, _dir) = linked(agent);
    let fake = Arc::new(Fake::default());
    hub.set_integrations(Arc::clone(&fake) as Arc<dyn HubIntegrations>);
    hub.set_app_tools(Arc::new(AppTools));
    hub.take_integration_call(
        &agent.to_hex(),
        call(agent, 1, "post_to_channel", serde_json::json!({})),
    );
    assert_eq!(
        answer(&mut rx).await.into_result(),
        Ok(serde_json::json!("app"))
    );
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
    let args = serde_json::json!({"limit": 1});
    hub.take_integration_call(
        &agent.to_hex(),
        call(agent, 2, "runpod_list_pods", args.clone()),
    );
    assert_eq!(answer(&mut rx).await.into_result(), Ok(args));
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn the_turns_request_carries_the_tools() {
    let ask = TurnAsk::default();
    let turn = super::super::turn::TurnPrompt::new(AgentId::new([5; 32]), ask)
        .with_hub_tools(vec![tool("runpod_list_pods")]);
    let json = serde_json::to_value(turn.request()).expect("json");
    assert_eq!(
        json["agent_capabilities"]["hub_tools"][0]["name"],
        "runpod_list_pods"
    );
}
