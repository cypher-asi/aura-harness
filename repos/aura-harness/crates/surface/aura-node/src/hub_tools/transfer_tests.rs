//! [`NodeTransferTool`] against a stub hub on the socket: the machine
//! asks only for the plan and the finish, and moves the bytes itself.

use std::sync::Arc;
use std::time::Duration;

use aura_core_protocol::cloud::{
    HubTool, IntegrationResult, MeshFrame, NodeTransfer, INTEGRATION_CALLS_SINCE,
};
use aura_core_types::AgentId;
use aura_exec_tools::render_network::transfer::{
    zip_testing::zip_bytes, FixedSpace, MemoryMover, TransferCaps, TransferEnd, TransferNotifier,
    TransferParts, TransferTimes, Transfers,
};
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::{HubCalls, NodeTransferTool};

struct Ends(mpsc::UnboundedSender<TransferEnd>);

impl TransferNotifier for Ends {
    fn ended(&self, end: &TransferEnd) {
        let _ = self.0.send(end.clone());
    }
}

fn spec(name: &str, kind: NodeTransfer) -> HubTool {
    HubTool {
        name: name.to_string(),
        description: "Render Network integration".to_string(),
        input_schema: json!({"type": "object"}),
        read_only: kind == NodeTransfer::Status,
        timeout_ms: 30_000,
        node_transfer: Some(kind),
    }
}

/// The stub hub: answer each call with `answer(args)`.
fn hub(
    calls: Arc<HubCalls>,
    mut rx: mpsc::UnboundedReceiver<MeshFrame>,
    answer: impl Fn(&Value) -> Value + Send + 'static,
) -> tokio::task::JoinHandle<Vec<Value>> {
    tokio::spawn(async move {
        let mut seen = Vec::new();
        while let Some(frame) = rx.recv().await {
            if let MeshFrame::IntegrationCall(call) = frame {
                let reply = answer(&call.args);
                seen.push(call.args);
                calls.answered(IntegrationResult::done(call.call_id, reply));
                if seen.len() == 2 {
                    return seen;
                }
            }
        }
        seen
    })
}

/// What a machine's hub socket answers for an upload: a one-part plan,
/// then the scene.
fn render_hub(args: &Value) -> Value {
    match args["node"]["step"].as_str() {
        Some("plan") => {
            let size = args["node"]["request"]["size"].clone();
            json!({"plan": {"upload_id": "up-1",
                            "parts": [{"number": 1, "url": "mem://up/1", "offset": 0, "len": size}]}})
        }
        _ => json!({"scene": {"id": "scene-7", "name": "shot.zip", "renderer": "cycles",
                              "ready": true, "targets": []}}),
    }
}

/// Hub calls whose transfers move bytes into `store` and tell `ends`,
/// linked to a hub that said hello: the hub's end of the socket.
fn machine(
    store: &Arc<MemoryMover>,
) -> (
    Arc<HubCalls>,
    mpsc::UnboundedReceiver<TransferEnd>,
    mpsc::UnboundedReceiver<MeshFrame>,
) {
    let transfers = Arc::new(Transfers::with_parts(TransferParts {
        mover: Arc::clone(store) as _,
        disk: Arc::new(FixedSpace(None)),
        times: TransferTimes::default(),
        caps: TransferCaps::default(),
    }));
    let (end_tx, ends) = mpsc::unbounded_channel();
    transfers.set_notifier(Arc::new(Ends(end_tx)));
    let calls = Arc::new(HubCalls::with_transfers(transfers));
    let (tx, rx) = mpsc::unbounded_channel();
    calls.attach(tx.clone());
    calls.hub_said(&tx, INTEGRATION_CALLS_SINCE);
    (calls, ends, rx)
}

#[tokio::test]
async fn an_upload_moves_its_bytes_here_and_asks_the_hub_to_plan_and_finish() {
    let store = Arc::new(MemoryMover::new());
    let (calls, mut ends, rx) = machine(&store);
    let stub = hub(Arc::clone(&calls), rx, render_hub);

    let dir = tempfile::tempdir().unwrap();
    let zip = zip_bytes(&[("shot.blend", b"BLENDER")], false);
    std::fs::write(dir.path().join("shot.zip"), &zip).unwrap();
    let agent = AgentId::new([3; 32]);
    let upload = NodeTransferTool::new(
        Arc::clone(&calls),
        spec("render_network_upload_scene", NodeTransfer::Upload),
        agent,
        NodeTransfer::Upload,
    );
    let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(agent);
    let started = upload
        .execute(&ctx, json!({"path": "shot.zip"}))
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&started.stdout).contains("tr-1"));
    let end = tokio::time::timeout(Duration::from_secs(5), ends.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(end.ok && end.summary.contains("scene-7"), "{}", end.summary);
    assert_eq!(store.object("mem://up/1").unwrap(), zip);
    let seen = stub.await.unwrap();
    assert_eq!(seen[1]["node"]["parts"][0]["etag"], "\"etag-1\"");

    let status = NodeTransferTool::new(
        Arc::clone(&calls),
        spec("render_network_transfer_status", NodeTransfer::Status),
        agent,
        NodeTransfer::Status,
    );
    let shown = status.execute(&ctx, json!({})).await.unwrap();
    assert!(String::from_utf8_lossy(&shown.stdout).contains("\"done\""));
}

#[tokio::test]
async fn another_agent_s_transfer_is_refused_before_anything_is_sent() {
    let calls = Arc::new(HubCalls::new());
    let (tx, mut rx) = mpsc::unbounded_channel();
    calls.attach(tx.clone());
    calls.hub_said(&tx, INTEGRATION_CALLS_SINCE);
    let tool = NodeTransferTool::new(
        Arc::clone(&calls),
        spec("render_network_download_outputs", NodeTransfer::Download),
        AgentId::new([1; 32]),
        NodeTransfer::Download,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(AgentId::new([2; 32]));
    assert!(tool.execute(&ctx, json!({"job_id": "j"})).await.is_err());
    assert!(rx.try_recv().is_err());
}
