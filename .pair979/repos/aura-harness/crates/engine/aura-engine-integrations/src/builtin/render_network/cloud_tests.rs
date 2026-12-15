//! Render Network for cloud agents (phase R4), through
//! [`Registry::call_from_cloud`]: its tools run on the hub, transfers in
//! steps a machine sends, and with no key a cloud call fails at once.

use super::RenderNetwork;
use crate::{CloudTools, IntegrationError, MemorySecrets, NodeTransfer, Registry, Secret};
use aura_exec_tools::render_network::fake::FakeRender;
use aura_exec_tools::render_network::transfer::{ArchiveKind, UploadRequest};
use aura_exec_tools::render_network::{RenderApi, Renderer, SpendLedger, SystemClock};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

const TOKEN: &str = "rndr_cloud_token_8d1e";
const AGENT: &str = "c0ffee";

async fn registry(connect: bool) -> Registry {
    let fake: Arc<dyn RenderApi> = Arc::new(FakeRender::new(TOKEN));
    let ledger = Arc::new(SpendLedger::in_memory(Arc::new(SystemClock)));
    let mut registry = Registry::new(Arc::new(MemorySecrets::default()));
    registry
        .add(Arc::new(RenderNetwork::with_api(fake, ledger)))
        .unwrap();
    if connect {
        registry
            .connect("render-network", Secret::new(TOKEN))
            .await
            .unwrap();
    }
    registry
}

#[tokio::test]
async fn cloud_agents_get_the_tools_and_transfers_run_on_the_machine() {
    let registry = registry(true).await;
    let manifest = registry.get("render-network").unwrap().manifest();
    assert_eq!(manifest.cloud_tools, CloudTools::OnHub);
    let on_node = |name: &str| manifest.tool(name).unwrap().on_node;
    assert_eq!(on_node("upload_scene"), Some(NodeTransfer::Upload));
    assert_eq!(on_node("download_outputs"), Some(NodeTransfer::Download));
    assert_eq!(on_node("transfer_status"), Some(NodeTransfer::Status));
    assert_eq!(on_node("create_job"), None, "spending runs on the hub");

    let request = UploadRequest {
        name: "shot.zip".to_string(),
        size: 100,
        renderer: Renderer::Cycles,
        kind: ArchiveKind::Zip,
    };
    let plan = registry
        .call_from_cloud(
            "render-network",
            "upload_scene",
            json!({"node": {"step": "plan", "request": request}}),
            AGENT,
        )
        .await
        .unwrap();
    assert_eq!(plan["plan"]["parts"][0]["len"], 100);
    let parts = json!([{"number": 1, "etag": "\"e1\""}]);
    let upload_id = plan["plan"]["upload_id"].clone();
    let scene = registry
        .call_from_cloud(
            "render-network",
            "upload_scene",
            json!({"node": {"step": "finish", "upload_id": upload_id, "parts": parts}}),
            AGENT,
        )
        .await
        .unwrap();
    assert_eq!(scene["scene"]["id"], "scene-1");
    assert!(!scene.to_string().contains(&TOKEN[5..]));
}

#[tokio::test]
async fn an_older_machine_is_asked_to_update() {
    let registry = registry(true).await;
    let error = registry
        .call_from_cloud(
            "render-network",
            "upload_scene",
            json!({"path": "a.zip"}),
            AGENT,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, IntegrationError::BadArgs { .. }), "{error}");
    assert!(
        error.to_string().contains("Update this machine's aura"),
        "{error}"
    );
}

#[tokio::test]
async fn without_a_key_a_cloud_call_fails_at_once() {
    let registry = registry(false).await;
    let call = registry.call_from_cloud("render-network", "list_jobs", json!({}), AGENT);
    let error = tokio::time::timeout(Duration::from_secs(2), call)
        .await
        .expect("never hangs")
        .unwrap_err();
    assert!(
        error.to_string().contains("Render API key not set"),
        "{error}"
    );
}
