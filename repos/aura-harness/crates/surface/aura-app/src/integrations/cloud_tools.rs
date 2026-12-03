//! The app's integrations as the cloud hub runs them for cloud agents
//! (`docs/render-network-and-vault.md`, C2): [`HubIntegrations`] over
//! [`Integrations`]. Only integrations whose manifest says
//! [`CloudTools::OnHub`] are offered; each call goes through
//! [`aura_engine_integrations::Registry::call_from_cloud`], which checks
//! Access and connection again, reads the credential as a cloud use and
//! audits refusals.

use super::{read, Integrations};
use async_trait::async_trait;
use aura_core_protocol::cloud::{HubTool, NodeTransfer};
use aura_engine_cloud::hub::HubIntegrations;
use aura_engine_integrations::{tool_name, CloudTools, Manifest, ToolSpec, DEFAULT_TIMEOUT};

/// The protocol's name for `transfer`, which the node runs itself.
const fn node_transfer(transfer: aura_engine_integrations::NodeTransfer) -> NodeTransfer {
    match transfer {
        aura_engine_integrations::NodeTransfer::Upload => NodeTransfer::Upload,
        aura_engine_integrations::NodeTransfer::Download => NodeTransfer::Download,
        aura_engine_integrations::NodeTransfer::Status => NodeTransfer::Status,
    }
}
use aura_exec_tools::Tool;
use std::sync::Arc;

/// The app's integrations, for the cloud hub.
pub(super) struct CloudIntegrations(pub(super) Arc<Integrations>);

impl CloudIntegrations {
    /// The manifest and spec of the tool agents see as `name`, among the
    /// integrations that run for cloud agents.
    fn find(&self, name: &str) -> Option<(Manifest, ToolSpec)> {
        self.0.registry.list().into_iter().find_map(|manifest| {
            if manifest.cloud_tools != CloudTools::OnHub {
                return None;
            }
            manifest
                .tools
                .iter()
                .find(|spec| tool_name(&manifest.id, &spec.name) == name)
                .map(|spec| (manifest.clone(), spec.clone()))
        })
    }
}

#[async_trait]
impl HubIntegrations for CloudIntegrations {
    fn tools_for(&self, agent: &str) -> Vec<HubTool> {
        let connected = read(&self.0.connected).clone();
        let registry = &self.0.registry;
        let on_hub = |id: &aura_engine_integrations::IntegrationId| {
            connected.contains(id)
                && registry
                    .get(id.as_str())
                    .is_some_and(|i| i.manifest().cloud_tools == CloudTools::OnHub)
        };
        registry
            .tools_where((agent, None), on_hub)
            .iter()
            .map(|tool| {
                let definition = tool.definition();
                let spec = tool.spec();
                let timeout = spec.timeout.unwrap_or(DEFAULT_TIMEOUT);
                HubTool {
                    name: definition.name,
                    description: definition.description,
                    input_schema: definition.input_schema,
                    read_only: spec.effect.is_read(),
                    timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
                    node_transfer: spec.on_node.map(node_transfer),
                }
            })
            .collect()
    }

    async fn call(
        &self,
        agent: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let Some((manifest, spec)) = self.find(tool) else {
            return Err(format!("no integration tool {tool} runs for cloud agents"));
        };
        self.0
            .registry
            .call_from_cloud(manifest.id.as_str(), &spec.name, args, agent)
            .await
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::BuiltinOptions;
    use aura_engine_integrations::{
        AuthKind, HealthReport, Integration, IntegrationContext, IntegrationError, IntegrationId,
        KeyAuth, Registry, Secret, SecretStore, ToolEffect, VaultSecrets,
    };
    use aura_store_vault::{AuditAction, AuditFilter, SystemClock, UseContext, Vault};

    const AGENT: &str = "aa";

    struct Svc(Manifest);

    fn svc(id: &str, cloud_tools: CloudTools) -> Arc<dyn Integration> {
        let mut manifest = Manifest::new(IntegrationId::new(id).unwrap(), id);
        manifest.auth = AuthKind::ApiKey(KeyAuth {
            label: "Key".to_string(),
            env: Vec::new(),
            hint: String::new(),
        });
        manifest.tools = vec![ToolSpec {
            name: "say".to_string(),
            description: "Say it".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
            effect: ToolEffect::Spends,
            timeout: None,
            // A transfer-like tool, to check it reaches the run request.
            on_node: (id == "pods").then_some(aura_engine_integrations::NodeTransfer::Download),
        }];
        manifest.cloud_tools = cloud_tools;
        Arc::new(Svc(manifest))
    }

    #[async_trait]
    impl Integration for Svc {
        fn manifest(&self) -> &Manifest {
            &self.0
        }

        async fn health(
            &self,
            _ctx: &IntegrationContext,
        ) -> Result<HealthReport, IntegrationError> {
            Ok(HealthReport::new("ok"))
        }

        async fn call_tool(
            &self,
            ctx: &IntegrationContext,
            _tool: &str,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, IntegrationError> {
            ctx.require_secret("add one")?;
            Ok(args)
        }
    }

    /// Two connected integrations, one run for cloud agents, with keys in
    /// a vault.
    async fn cloud() -> (CloudIntegrations, Arc<Vault>) {
        let vault = Arc::new(Vault::in_memory(Arc::new(SystemClock)));
        let secrets = Arc::new(VaultSecrets::new(Arc::clone(&vault)));
        let mut registry = Registry::new(Arc::clone(&secrets) as Arc<dyn SecretStore>);
        for (id, tools) in [("pods", CloudTools::OnHub), ("local", CloudTools::Never)] {
            registry.add(svc(id, tools)).unwrap();
            secrets
                .put(&IntegrationId::new(id).unwrap(), &Secret::new("key-1"))
                .unwrap();
        }
        let service = Arc::new(Integrations::with_registry(
            registry,
            BuiltinOptions::default(),
        ));
        service.refresh().await;
        (CloudIntegrations(service), vault)
    }

    #[tokio::test]
    async fn only_tools_that_run_for_cloud_agents_are_offered() {
        let (cloud, _vault) = cloud().await;
        let tools = cloud.tools_for(AGENT);
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(names, ["pods_say"]);
        assert!(!tools[0].read_only, "a spending tool isn't read-only");
        assert_eq!(tools[0].timeout_ms, 10_000);
        assert_eq!(tools[0].node_transfer, Some(NodeTransfer::Download));
    }

    #[tokio::test]
    async fn a_call_runs_on_the_hub_and_is_audited_as_from_the_cloud() {
        let (cloud, vault) = cloud().await;
        let args = serde_json::json!({"n": 1});
        let answer = cloud.call(AGENT, "pods_say", args.clone()).await;
        assert_eq!(answer, Ok(args));
        let principal = UseContext::for_agent("pods", AGENT, None)
            .from_cloud()
            .principal();
        let audited = vault
            .audit(&AuditFilter::default())
            .unwrap()
            .into_iter()
            .any(|event| event.action == AuditAction::Use && event.principal == principal);
        assert!(audited);
    }

    #[test]
    fn render_network_s_transfers_run_on_the_machine() {
        let service = Integrations::with_registry(
            Registry::new(Arc::new(aura_engine_integrations::MemorySecrets::default())),
            BuiltinOptions::default(),
        );
        let render = service.registry.get("render-network").unwrap().manifest();
        assert_eq!(render.cloud_tools, CloudTools::OnHub);
        // The shipped backend backs only the estimate; map every kind.
        for (from, to) in [
            (
                aura_engine_integrations::NodeTransfer::Upload,
                NodeTransfer::Upload,
            ),
            (
                aura_engine_integrations::NodeTransfer::Download,
                NodeTransfer::Download,
            ),
            (
                aura_engine_integrations::NodeTransfer::Status,
                NodeTransfer::Status,
            ),
        ] {
            assert_eq!(node_transfer(from), to);
        }
    }

    #[tokio::test]
    async fn unknown_and_local_only_tools_are_refused() {
        let (cloud, _vault) = cloud().await;
        for name in ["local_say", "nothing_here"] {
            let why = cloud.call(AGENT, name, serde_json::json!({})).await;
            assert!(why.unwrap_err().contains("runs for cloud agents"), "{name}");
        }
    }
}
