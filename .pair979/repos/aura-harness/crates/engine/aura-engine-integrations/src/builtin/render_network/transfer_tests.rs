//! Render Network's transfers and its missing key, through a
//! [`Registry`]: the workspace reaches the tools, and without a key
//! every call fails at once with "Render API key not set".

use super::RenderNetwork;
use crate::{IntegrationError, MemorySecrets, Registry, Secret, Status};
use aura_exec_tools::render_network::fake::FakeRender;
use aura_exec_tools::render_network::transfer::{
    zip_testing::zip_bytes, FixedSpace, MemoryMover, TransferCaps, TransferEnd, TransferNotifier,
    TransferParts, TransferTimes, Transfers,
};
use aura_exec_tools::render_network::{RenderApi, SpendLedger, SystemClock};
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const TOKEN: &str = "rndr_transfer_token_3c9a";
const AGENT: &str = "a1b2";

struct Ends(mpsc::UnboundedSender<TransferEnd>);

impl TransferNotifier for Ends {
    fn ended(&self, end: &TransferEnd) {
        let _ = self.0.send(end.clone());
    }
}

/// A connected Render Network on a fake keeping its bytes in memory.
async fn connected() -> (
    Arc<Registry>,
    Arc<FakeRender>,
    mpsc::UnboundedReceiver<TransferEnd>,
) {
    let store = Arc::new(MemoryMover::new());
    let fake = Arc::new(FakeRender::new(TOKEN).with_store(Arc::clone(&store), 64));
    let transfers = Arc::new(Transfers::with_parts(TransferParts {
        mover: store,
        disk: Arc::new(FixedSpace(None)),
        times: TransferTimes::default(),
        caps: TransferCaps::default(),
    }));
    let (tx, ends) = mpsc::unbounded_channel();
    transfers.set_notifier(Arc::new(Ends(tx)));
    let ledger = Arc::new(SpendLedger::in_memory(Arc::new(SystemClock)));
    let render = RenderNetwork::with_api(Arc::clone(&fake) as Arc<dyn RenderApi>, ledger)
        .with_transfers(transfers);
    let mut registry = Registry::new(Arc::new(MemorySecrets::default()));
    registry.add(Arc::new(render)).unwrap();
    registry
        .connect("render-network", Secret::new(TOKEN))
        .await
        .unwrap();
    (Arc::new(registry), fake, ends)
}

fn workspace_with_scene() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let zip = zip_bytes(&[("shot.blend", b"BLENDER")], false);
    std::fs::write(dir.path().join("shot.zip"), zip).unwrap();
    dir
}

#[tokio::test]
async fn an_agent_tool_uploads_from_its_own_workspace() {
    let (registry, fake, mut ends) = connected().await;
    let workspace = workspace_with_scene();
    let tool = registry
        .tools_where((AGENT, None), |_| true)
        .into_iter()
        .find(|tool| tool.name() == "render_network_upload_scene")
        .expect("offered with a backend that can upload");
    let ctx = ToolContext::new(
        Sandbox::new(workspace.path()).unwrap(),
        ToolConfig::default(),
    );
    let result = tool
        .execute(&ctx, json!({"path": "shot.zip"}))
        .await
        .unwrap();
    assert!(
        String::from_utf8_lossy(&result.stdout).contains("transfer_id"),
        "{result:?}"
    );
    let end = tokio::time::timeout(Duration::from_secs(5), ends.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(end.ok && end.agent == AGENT, "{end:?}");
    assert_eq!(fake.scenes()[0].name, "shot.zip");
}

#[tokio::test]
async fn a_call_without_a_workspace_moves_nothing() {
    let (registry, _fake, _ends) = connected().await;
    let error = registry
        .call(
            "render-network",
            "upload_scene",
            json!({"path": "shot.zip"}),
            (AGENT, None),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, IntegrationError::BadArgs { .. }), "{error}");
    assert!(error.to_string().contains("has no workspace"), "{error}");

    let workspace = workspace_with_scene();
    let outside = registry
        .call_at(
            "render-network",
            "upload_scene",
            json!({"path": "../etc/shot.zip"}),
            (AGENT, None),
            Some(workspace.path()),
        )
        .await
        .unwrap_err();
    assert!(
        outside
            .to_string()
            .contains("outside the agent's workspace"),
        "{outside}"
    );
}

#[tokio::test]
async fn without_a_key_every_call_fails_at_once_saying_so() {
    let mut registry = Registry::new(Arc::new(MemorySecrets::default()));
    let fake: Arc<dyn RenderApi> = Arc::new(FakeRender::new(TOKEN));
    let ledger = Arc::new(SpendLedger::in_memory(Arc::new(SystemClock)));
    registry
        .add(Arc::new(RenderNetwork::with_api(fake, ledger)))
        .unwrap();
    let Status::NotConnected { hint } = registry.status("render-network").await.unwrap() else {
        panic!("no key, not connected");
    };
    assert!(hint.starts_with("Render API key not set"), "{hint}");

    let workspace = workspace_with_scene();
    let calls = [
        (
            "estimate",
            json!({"tier": "economy", "first_frame": 1, "last_frame": 2}),
        ),
        ("upload_scene", json!({"path": "shot.zip"})),
        ("create_job", json!({})),
    ];
    for (tool, args) in calls {
        let call = registry.call_at(
            "render-network",
            tool,
            args,
            (AGENT, None),
            Some(workspace.path()),
        );
        let error = tokio::time::timeout(Duration::from_secs(2), call)
            .await
            .expect("fails at once, never hangs")
            .unwrap_err();
        assert!(
            matches!(error, IntegrationError::NotConnected { .. }),
            "{tool}: {error}"
        );
        assert!(
            error.to_string().contains("Render API key not set"),
            "{tool}: {error}"
        );
    }
    let test = tokio::time::timeout(Duration::from_secs(2), registry.test("render-network"))
        .await
        .expect("Test fails at once")
        .unwrap_err();
    assert!(
        test.to_string().contains("Render API key not set"),
        "{test}"
    );
}
