//! The Render Network adapter through a [`Registry`]: the shipped
//! backend, and a fake one for the tools. No real Render calls, no real
//! spending.

use super::RenderNetwork;
use crate::{AuthKind, CloudDelivery, IntegrationError, MemorySecrets, Registry, Secret, Status};
use crate::{IntegrationContext, SecretSource};
use aura_exec_tools::render_network::fake::FakeRender;
use aura_exec_tools::render_network::{RenderApi, SpendLedger, SystemClock};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const TOKEN: &str = "rndr_adapter_token_77f0c1d2";

fn registry(integration: RenderNetwork) -> Registry {
    let mut registry = Registry::new(Arc::new(MemorySecrets::default()));
    registry.add(Arc::new(integration)).unwrap();
    registry
}

fn ledger() -> Arc<SpendLedger> {
    Arc::new(SpendLedger::in_memory(Arc::new(SystemClock)))
}

fn assert_no_token(text: &str) {
    assert!(!text.contains(&TOKEN[5..]), "the token leaked into: {text}");
}

#[test]
fn it_signs_in_with_a_scoped_token_that_stays_on_the_hub() {
    let render = RenderNetwork::new(None);
    let manifest = crate::Integration::manifest(&render);
    assert_eq!(manifest.id.as_str(), "render-network");
    assert_eq!(manifest.name, "Render Network");
    let AuthKind::ApiKey(key) = &manifest.auth else {
        panic!(
            "a token, never a username and password: {:?}",
            manifest.auth
        );
    };
    assert_eq!(key.label, "Access token");
    assert_eq!(key.env, ["RENDER_NETWORK_TOKEN"]);
    assert!(key.hint.contains("not All"), "{}", key.hint);
    assert_eq!(manifest.cloud, CloudDelivery::Never);
}

#[test]
fn only_the_tools_the_backend_can_back_are_offered() {
    let shipped = RenderNetwork::new(None);
    let names: Vec<&str> = crate::Integration::manifest(&shipped)
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert_eq!(names, ["estimate"], "nothing billable without Render's API");

    let fake: Arc<dyn RenderApi> = Arc::new(FakeRender::new(TOKEN));
    let full = RenderNetwork::with_api(fake, ledger());
    let manifest = crate::Integration::manifest(&full);
    assert_eq!(manifest.tools.len(), 11);
    let effect = |name: &str| manifest.tool(name).unwrap().effect.label();
    assert_eq!(effect("create_job"), "spends money");
    assert_eq!(effect("approve_frames"), "spends money");
    assert_eq!(effect("cancel_job"), "changes");
    assert_eq!(effect("upload_scene"), "changes");
    assert_eq!(effect("download_outputs"), "changes");
    assert_eq!(effect("transfer_status"), "reads");
    assert_eq!(effect("job_status"), "reads");
}

#[tokio::test]
async fn connecting_stores_the_token_and_the_report_says_it_wasn_t_checked() {
    let registry = registry(RenderNetwork::new(None));
    let report = registry
        .connect("render-network", Secret::new(format!(" {TOKEN} ")))
        .await
        .unwrap();
    assert!(
        report.summary.contains("not checked with Render"),
        "{}",
        report.summary
    );
    assert_no_token(&format!("{report:?}"));
    assert_eq!(
        registry.status("render-network").await.unwrap(),
        Status::Connected {
            via: "stored access token".to_string()
        }
    );
    let stored = registry.stored_secret("render-network").unwrap().unwrap();
    assert_eq!(stored.expose().trim(), TOKEN);
}

#[tokio::test]
async fn a_token_with_spaces_is_refused_and_nothing_is_stored() {
    let registry = registry(RenderNetwork::new(None));
    let pasted = format!("Bearer {TOKEN}");
    let error = registry
        .connect("render-network", Secret::new(pasted))
        .await
        .unwrap_err();
    assert!(
        matches!(error, IntegrationError::BadConfig { .. }),
        "{error}"
    );
    assert_no_token(&format!("{error} {error:?}"));
    assert!(registry.stored_secret("render-network").unwrap().is_none());
}

#[tokio::test]
async fn test_reads_the_account_when_the_backend_can() {
    let fake: Arc<dyn RenderApi> = Arc::new(FakeRender::new(TOKEN));
    let registry = registry(RenderNetwork::with_api(fake, ledger()));
    let report = registry
        .connect("render-network", Secret::new(TOKEN))
        .await
        .unwrap();
    assert_eq!(report.summary, "account acct-1, 100.00 credits");
    assert_eq!(report.detail.as_deref(), Some("a***@example.com"));

    let wrong = registry
        .connect("render-network", Secret::new("rndr_wrong_token"))
        .await
        .unwrap_err();
    assert!(
        matches!(wrong, IntegrationError::Http { status: 401, .. }),
        "{wrong}"
    );
}

#[tokio::test]
async fn a_tool_call_records_the_calling_agent_in_the_ledger() {
    let fake = Arc::new(FakeRender::new(TOKEN));
    let ledger = ledger();
    let render =
        RenderNetwork::with_api(Arc::clone(&fake) as Arc<dyn RenderApi>, Arc::clone(&ledger));
    let registry = registry(render);
    registry
        .connect("render-network", Secret::new(TOKEN))
        .await
        .unwrap();
    for (key, value) in [("ob_score", "1000"), ("economy_credits_per_obh", "0.1")] {
        registry
            .configure("render-network", key, value)
            .await
            .unwrap();
    }
    let args = json!({"scene_id": "scene-1", "tier": "economy", "first_frame": 1,
                      "last_frame": 10, "seconds_per_frame": 36});
    let answer = registry
        .call("render-network", "create_job", args, ("agent-7", None))
        .await
        .unwrap();
    assert_no_token(&answer.to_string());
    let rows = ledger.rows().await.unwrap();
    assert_eq!(
        (rows[0].job_id.as_str(), rows[0].agent.as_str()),
        ("job-1", "agent-7")
    );

    let over = json!({"scene_id": "scene-1", "tier": "economy", "first_frame": 1,
                      "last_frame": 100, "seconds_per_frame": 36});
    let refused = registry
        .call("render-network", "create_job", over, ("agent-7", None))
        .await
        .unwrap_err();
    assert!(
        matches!(refused, IntegrationError::Refused { .. }),
        "{refused}"
    );
    assert_eq!(fake.created().len(), 1);
}

#[tokio::test]
async fn the_shipped_backend_refuses_tools_it_doesn_t_offer() {
    let registry = registry(RenderNetwork::new(None));
    registry
        .connect("render-network", Secret::new(TOKEN))
        .await
        .unwrap();
    let error = registry
        .call("render-network", "create_job", json!({}), ("a", None))
        .await
        .unwrap_err();
    assert!(
        matches!(error, IntegrationError::UnknownTool { .. }),
        "{error}"
    );
    let args = json!({"tier": "economy", "first_frame": 1, "last_frame": 4});
    let answer = registry
        .call("render-network", "estimate", args, ("a", None))
        .await
        .unwrap();
    assert_eq!(answer["estimate"]["credits"], serde_json::Value::Null);
}

#[tokio::test]
async fn a_bad_limit_makes_it_misconfigured() {
    let registry = registry(RenderNetwork::new(None));
    let error = registry
        .configure("render-network", "allowed_tiers", "gold")
        .await
        .unwrap_err();
    assert!(error.to_string().contains("must be one of"), "{error}");

    // A value the panel's field takes but the limits can't, as a
    // hand-edited config.json could hold.
    let config = BTreeMap::from([("max_frames_per_job".to_string(), "1e10".to_string())]);
    let id = crate::IntegrationId::new("render-network").unwrap();
    let ctx = IntegrationContext::new(id, reqwest::Client::new(), Duration::from_secs(1))
        .with_config(config)
        .with_secret(Secret::new(TOKEN), SecretSource::Stored);
    let status = crate::Integration::status(&RenderNetwork::new(None), &ctx).await;
    let Status::Misconfigured { why } = status else {
        panic!("{status:?}");
    };
    assert!(
        why.contains("max_frames_per_job must be a whole number"),
        "{why}"
    );
}
