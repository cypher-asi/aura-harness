//! Cloud agents' calls through the hub (phase C2): only an integration
//! that runs its tools for cloud agents takes them, the credential is
//! read from the vault as a cloud use, and every refusal is audited.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use async_trait::async_trait;
use aura_engine_integrations::{
    Access, AuthKind, CloudTools, HealthReport, Integration, IntegrationContext, IntegrationError,
    IntegrationId, KeyAuth, Manifest, Registry, Secret, SecretStore, ToolEffect, ToolSpec,
    VaultSecrets,
};
use aura_store_vault::{
    AuditAction, AuditEvent, AuditFilter, DenyReason, FixedClock, UseContext, Vault,
};
use std::sync::Arc;

const AGENT: &str = "aa";

/// A service with one tool, `echo`, that reports where its key came from.
struct Echo {
    manifest: Manifest,
}

fn echo(id: &str, cloud_tools: CloudTools) -> Arc<dyn Integration> {
    let mut manifest = Manifest::new(IntegrationId::new(id).unwrap(), id);
    manifest.auth = AuthKind::ApiKey(KeyAuth {
        label: "API key".to_string(),
        env: vec![format!(
            "AURA_TEST_{}_KEY",
            id.to_uppercase().replace('-', "_")
        )],
        hint: "add one".to_string(),
    });
    manifest.tools = vec![ToolSpec {
        name: "echo".to_string(),
        description: "Echo".to_string(),
        input_schema: serde_json::json!({"type": "object"}),
        effect: ToolEffect::Read,
        timeout: None,
        on_node: None,
    }];
    manifest.cloud_tools = cloud_tools;
    Arc::new(Echo { manifest })
}

#[async_trait]
impl Integration for Echo {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn health(&self, _ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        Ok(HealthReport::new("ok"))
    }

    async fn call_tool(
        &self,
        ctx: &IntegrationContext,
        _tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, IntegrationError> {
        let key = ctx.require_secret("add one")?;
        Ok(
            serde_json::json!({ "key_len": key.expose().len(), "args": args, "caller": ctx.caller() }),
        )
    }
}

/// A registry of `integrations` keeping keys in a vault, which it returns.
fn registry(integrations: Vec<Arc<dyn Integration>>) -> (Registry, Arc<Vault>) {
    let vault = Arc::new(Vault::in_memory(Arc::new(FixedClock::new(1_000))));
    let secrets = Arc::new(VaultSecrets::new(Arc::clone(&vault)));
    let mut registry = Registry::new(secrets);
    for integration in integrations {
        registry.add(integration).unwrap();
    }
    (registry, vault)
}

fn store_key(vault: &Arc<Vault>, id: &str) {
    let secrets = VaultSecrets::new(Arc::clone(vault));
    secrets
        .put(&IntegrationId::new(id).unwrap(), &Secret::new("key-0123"))
        .unwrap();
}

fn newest(vault: &Vault, action: AuditAction) -> AuditEvent {
    vault
        .audit(&AuditFilter::default())
        .unwrap()
        .into_iter()
        .find(|event| event.action == action)
        .unwrap_or_else(|| panic!("no {action:?} row"))
}

fn cloud(id: &str) -> UseContext {
    UseContext::for_agent(id, AGENT, None).from_cloud()
}

#[tokio::test]
async fn an_on_hub_call_reads_the_key_as_a_cloud_use() {
    let (registry, vault) = registry(vec![echo("pods", CloudTools::OnHub)]);
    store_key(&vault, "pods");
    let answer = registry
        .call_from_cloud("pods", "echo", serde_json::json!({"n": 1}), AGENT)
        .await
        .unwrap();
    assert_eq!(answer["key_len"], 8);
    assert_eq!(answer["caller"], AGENT);
    let used = newest(&vault, AuditAction::Use);
    assert_eq!(used.principal, cloud("pods").principal());
}

#[tokio::test]
async fn an_integration_not_for_cloud_agents_is_refused_and_audited() {
    let (registry, vault) = registry(vec![echo("local-only", CloudTools::Never)]);
    store_key(&vault, "local-only");
    let refused = registry
        .call_from_cloud("local-only", "echo", serde_json::json!({}), AGENT)
        .await
        .unwrap_err();
    assert!(matches!(refused, IntegrationError::NotForCloud { .. }));
    let denied = newest(&vault, AuditAction::Deny);
    assert_eq!(denied.reason, Some(DenyReason::NotForCloud));
    assert_eq!(denied.principal, cloud("local-only").principal());
    assert!(
        vault
            .audit(&AuditFilter::default())
            .unwrap()
            .iter()
            .all(|event| event.action != AuditAction::Use || event.principal != denied.principal),
        "the key was never read for the agent"
    );
}

#[tokio::test]
async fn an_access_refusal_is_audited_for_cloud_and_local_agents() {
    let (registry, vault) = registry(vec![echo("narrow", CloudTools::OnHub)]);
    store_key(&vault, "narrow");
    registry
        .set_access(
            "narrow",
            Access::Only {
                agents: vec!["someone-else".to_string()],
                channels: Vec::new(),
            },
        )
        .await
        .unwrap();
    let refused = registry
        .call_from_cloud("narrow", "echo", serde_json::json!({}), AGENT)
        .await
        .unwrap_err();
    assert!(matches!(refused, IntegrationError::Denied { .. }));
    let denied = newest(&vault, AuditAction::Deny);
    assert_eq!(denied.reason, Some(DenyReason::Agent));
    assert_eq!(denied.principal, cloud("narrow").principal());

    let local = registry
        .call("narrow", "echo", serde_json::json!({}), (AGENT, None))
        .await;
    assert!(matches!(local, Err(IntegrationError::Denied { .. })));
    let denied = newest(&vault, AuditAction::Deny);
    let principal = UseContext::for_agent("narrow", AGENT, None).principal();
    assert_eq!(denied.principal, principal);
}

#[tokio::test]
async fn a_key_from_the_hubs_environment_works_without_a_vault_entry() {
    std::env::set_var("AURA_TEST_FROM_ENV_KEY", "env-key");
    let (registry, vault) = registry(vec![echo("from-env", CloudTools::OnHub)]);
    let answer = registry
        .call_from_cloud("from-env", "echo", serde_json::json!({}), AGENT)
        .await
        .unwrap();
    assert_eq!(answer["key_len"], 7);
    assert!(vault.list().unwrap().is_empty());
}

#[test]
fn built_ins_that_run_tools_on_the_hub_for_cloud_agents() {
    use aura_engine_integrations::builtin::{builtin, BuiltinOptions};
    let on_hub: Vec<String> = builtin(BuiltinOptions::default())
        .iter()
        .filter(|integration| integration.manifest().cloud_tools == CloudTools::OnHub)
        .map(|integration| integration.manifest().id.to_string())
        .collect();
    assert_eq!(
        on_hub,
        [
            "runpod",
            "render-network",
            "render-hosting",
            "vercel",
            "heroku"
        ]
    );
}
