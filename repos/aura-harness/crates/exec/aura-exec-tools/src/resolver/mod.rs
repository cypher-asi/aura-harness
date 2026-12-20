//! Tool resolver — unified dispatch layer for tool execution.
//!
//! The resolver adds catalog-based visibility and domain tool dispatch on top
//! of [`ToolExecutor`](crate::ToolExecutor), which owns the internal built-in
//! tool implementations and permission checks.
//!
//! ## Layout (Wave 6 / T4)
//!
//! The original 1.6 KLoC `resolver.rs` was split into a directory:
//!
//! - [`installed`] — installed-tool HTTP dispatch (`execute_tool`,
//!   `execute_installed_tool`, `execute_runtime_installed_tool`). This is
//!   the entry point the `Executor` trait impl calls.
//! - [`trusted`] — trusted-integration runtime (GitHub / Linear / Slack /
//!   Brave / Resend) plus the generic `TrustedIntegrationRuntimeSpec`
//!   interpreter and all its supporting types + free helpers.
//! - [`runtime_headers`] — `apply_runtime_headers`,
//!   `apply_runtime_auth`, `runtime_url_with_auth` — the HTTP
//!   header-merging and auth-injection primitives shared by the JSON /
//!   form / raw request paths in `trusted`.
//! - [`json_paths`] — `insert_json_path` (Wave 3 hardened) plus the small
//!   `required_string` / `optional_string` / ... extraction helpers.
//!
//! `mod.rs` keeps only the `ToolResolver` struct, its constructor + light
//! delegation methods, and the `Executor` trait impl so kernel plumbing
//! keeps working unchanged.

use crate::catalog::ToolCatalog;
use crate::catalog::ToolProfile;
use crate::domain_tools::DomainToolExecutor;
use crate::error::ToolError;
use crate::net_guard::{self, PrivateAccess};
use crate::tool::{
    AgentControlHook, AgentReadHook, BackgroundProcessHook, CommandOutputHook,
    SubagentDispatchHook, Tool,
};
use crate::ToolConfig;
use crate::ToolExecutor;
use async_trait::async_trait;
use aura_core_types::{
    Action, ActionKind, Effect, EffectKind, EffectStatus, InstalledToolDefinition, ToolCall,
    ToolResult,
};
use aura_core_types::{
    AgentPermissions, AgentToolPermissions, ErrorChain, ToolDefinition, UserToolDefaults,
};
use aura_exec_traits::{ExecuteContext, Executor, ExecutorError, SpawnHook};
use bytes::Bytes;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, error, instrument, warn};

mod installed;
mod json_paths;
mod runtime_headers;
mod trusted;

/// Default total timeout for the resolver's shared HTTP client (both
/// installed-tool callbacks and trusted-provider calls).
///
/// A process-wide `.timeout()` on the client gives every request a hard
/// ceiling even when a caller forgets to layer one. (Wave 5 / T2.)
const RESOLVER_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Default connect-phase timeout: fast-fail DNS / TCP handshake failures.
const RESOLVER_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Per-request timeout for trusted-runtime provider calls (Linear, Slack,
/// Resend, etc.). Tighter than the client-wide fallback so a single slow
/// provider cannot stall an agent turn.
pub(crate) const TRUSTED_PROVIDER_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) const TRUSTED_INTEGRATION_RUNTIME_METADATA_KEY: &str = "trusted_integration_runtime";

/// Unified tool resolver providing both visibility and execution dispatch.
///
/// Composes [`ToolExecutor`](crate::ToolExecutor) for built-in tool execution
/// and adds domain tool routing (specs, tasks, project) on top.
///
/// Implements [`Executor`] so it can be plugged into the kernel layer
/// (scheduler, `ExecutorRouter`) as a drop-in replacement for `ToolExecutor`.
pub struct ToolResolver {
    catalog: Arc<ToolCatalog>,
    pub(super) inner: ToolExecutor,
    pub(super) domain_executor: Option<Arc<DomainToolExecutor>>,
    pub(super) installed_tools: HashMap<String, InstalledToolDefinition>,
    /// For installed-tool URLs: connects only to public addresses.
    http_client: Result<Client, String>,
    /// For the URLs `private_access` allows.
    private_client: Result<Client, String>,
    private_access: PrivateAccess,
}

impl ToolResolver {
    /// Create a resolver pre-loaded with all built-in tool handlers.
    ///
    /// The shared HTTP clients are built with a 30 s request ceiling and a
    /// 10 s connect timeout (Wave 5 / T2.2). Installed-tool URLs come from
    /// the run's caller, so they may only reach public addresses unless
    /// [`ToolConfig::installed_tool_private_access`] allows them.
    #[must_use]
    pub fn new(catalog: Arc<ToolCatalog>, config: ToolConfig) -> Self {
        let http_client = timed_client(net_guard::public_client_builder());
        let private_client = timed_client(Client::builder());
        let private_access = config.installed_tool_private_access.clone();
        Self {
            catalog,
            inner: ToolExecutor::new(config),
            domain_executor: None,
            installed_tools: HashMap::new(),
            http_client,
            private_client,
            private_access,
        }
    }

    /// The client to send an installed-tool request to `url` with.
    ///
    /// # Errors
    /// When `url` doesn't parse, or names a local or private address the
    /// config doesn't allow.
    pub(super) fn client_for(&self, url: &str) -> Result<&Client, ToolError> {
        let parsed = reqwest::Url::parse(url)
            .map_err(|e| ToolError::ExternalToolError(format!("invalid tool URL: {e}")))?;
        let client = if self.private_access.allows(&parsed) {
            &self.private_client
        } else {
            net_guard::check_host(&parsed).map_err(|e| ToolError::Forbidden(e.to_string()))?;
            &self.http_client
        };
        client
            .as_ref()
            .map_err(|e| ToolError::ExternalToolError(format!("no HTTP client: {e}")))
    }

    /// Attach a domain tool executor for specs/tasks/project dispatch.
    #[must_use]
    pub fn with_domain_executor(mut self, exec: Arc<DomainToolExecutor>) -> Self {
        self.domain_executor = Some(exec);
        self
    }

    /// Attach installed tools that should execute via HTTP callbacks.
    #[must_use]
    pub fn with_installed_tools(mut self, tools: Vec<InstalledToolDefinition>) -> Self {
        self.installed_tools = tools
            .into_iter()
            .map(|tool| (tool.name.clone(), tool))
            .collect();
        self
    }

    /// Attach cross-agent spawn persistence wiring.
    #[must_use]
    pub fn with_spawn_hook(mut self, hook: Arc<dyn SpawnHook>) -> Self {
        self.inner = self.inner.with_spawn_hook(hook);
        self
    }

    /// Attach cross-agent control wiring for `send_to_agent` and related tools.
    #[must_use]
    pub fn with_agent_control_hook(mut self, hook: Arc<dyn AgentControlHook>) -> Self {
        self.inner = self.inner.with_agent_control_hook(hook);
        self
    }

    /// Attach cross-agent read wiring for `get_agent_state`.
    #[must_use]
    pub fn with_agent_read_hook(mut self, hook: Arc<dyn AgentReadHook>) -> Self {
        self.inner = self.inner.with_agent_read_hook(hook);
        self
    }

    /// Have `git_ship` run its pre-ship check on the repo's merge runner.
    #[must_use]
    pub fn with_preship_hook(mut self, hook: Arc<dyn crate::git_tool::PreshipHook>) -> Self {
        self.inner = self.inner.with_preship_hook(hook);
        self
    }

    /// Have `git_ship` publish through `relay` where the workspace has no
    /// `origin`.
    #[must_use]
    pub fn with_ship_relay(mut self, relay: Arc<dyn crate::git_tool::ShipRelay>) -> Self {
        self.inner = self.inner.with_ship_relay(relay);
        self
    }

    /// Attach foreground subagent dispatch wiring.
    #[must_use]
    pub fn with_subagent_dispatch_hook(mut self, hook: Arc<dyn SubagentDispatchHook>) -> Self {
        self.inner = self.inner.with_subagent_dispatch_hook(hook);
        self
    }

    /// Attach where `run_command` hands its background commands.
    #[must_use]
    pub fn with_background_process_hook(mut self, hook: Arc<dyn BackgroundProcessHook>) -> Self {
        self.inner = self.inner.with_background_process_hook(hook);
        self
    }

    /// Show `hook` what foreground `run_command` calls print while they run.
    #[must_use]
    pub fn with_command_output_hook(mut self, hook: Arc<dyn CommandOutputHook>) -> Self {
        self.inner = self.inner.with_command_output_hook(hook);
        self
    }

    /// Attach caller scope/capability grants for cross-agent tools.
    #[must_use]
    pub fn with_caller_permissions(mut self, permissions: AgentPermissions) -> Self {
        self.inner = self.inner.with_caller_permissions(permissions);
        self
    }

    /// Attach tri-state tool permission context for child spawn subset checks.
    #[must_use]
    pub fn with_tool_permission_context(
        mut self,
        user_default: UserToolDefaults,
        permissions: Option<AgentToolPermissions>,
    ) -> Self {
        self.inner = self
            .inner
            .with_tool_permission_context(user_default, permissions);
        self
    }

    /// Attach originating user id for cross-agent delegate records.
    #[must_use]
    pub fn with_originating_user_id(mut self, user: impl Into<String>) -> Self {
        self.inner = self.inner.with_originating_user_id(user);
        self
    }

    /// Attach the caller's ancestor chain so the `task`/`spawn_agent`
    /// tools can enforce subagent depth + ancestor-cycle guards. The
    /// session (top-level) build leaves this empty; child subagent
    /// runs populate it from their lineage so nested spawns fire the
    /// guards in production.
    #[must_use]
    pub fn with_parent_chain(mut self, chain: Vec<aura_core_types::AgentId>) -> Self {
        self.inner = self.inner.with_parent_chain(chain);
        self
    }

    /// Attach the caller's upstream OS UUID so cross-agent tools can ship
    /// it as `originating_agent_id` to aura-os-server (instead of the
    /// truncated harness blake3 hash from `caller_agent_id.to_string()`).
    /// See [`ToolExecutor::with_caller_external_agent_id`] for the full
    /// rationale.
    #[must_use]
    pub fn with_caller_external_agent_id(mut self, agent_id: impl Into<String>) -> Self {
        self.inner = self.inner.with_caller_external_agent_id(agent_id);
        self
    }

    /// Attach the active aura-os project id for project-scoped agent delivery.
    #[must_use]
    pub fn with_caller_project_id(mut self, project_id: impl Into<String>) -> Self {
        self.inner = self.inner.with_caller_project_id(project_id);
        self
    }

    /// Attach the caller's resolved model id so cross-agent tools
    /// (`send_to_agent`, `delegate_task`) forward it to the target
    /// agent's turn. See [`ToolExecutor::with_caller_model_id`] for the
    /// rationale (cross-agent recipients usually have no server-side
    /// configured model).
    #[must_use]
    pub fn with_caller_model_id(mut self, model_id: impl Into<String>) -> Self {
        self.inner = self.inner.with_caller_model_id(model_id);
        self
    }

    /// Visible tools for a profile (delegates to the catalog + config).
    #[must_use]
    pub fn visible_tools(&self, profile: ToolProfile) -> Vec<ToolDefinition> {
        self.catalog.visible_tools(profile, self.inner.config())
    }

    /// Register an additional internal tool at runtime.
    pub fn register(&mut self, tool: Box<dyn Tool>) {
        self.inner.register(tool);
    }
}

/// `builder` with the resolver's timeouts. In the extremely rare event
/// that the TLS backend fails to initialize, installed-tool calls fail
/// with the reason rather than fall back to a client without the
/// public-address guard.
fn timed_client(builder: reqwest::ClientBuilder) -> Result<Client, String> {
    builder
        .timeout(RESOLVER_REQUEST_TIMEOUT)
        .connect_timeout(RESOLVER_CONNECT_TIMEOUT)
        .build()
        .map_err(|e| {
            let reason = ErrorChain(&e).to_string();
            warn!(error = %reason, "failed to build reqwest client for ToolResolver");
            reason
        })
}

// ---------------------------------------------------------------------------
// Executor trait impl  — allows the resolver to be used in ExecutorRouter
// ---------------------------------------------------------------------------

#[async_trait]
impl Executor for ToolResolver {
    #[instrument(skip(self, ctx, action), fields(action_id = %action.action_id))]
    async fn execute(
        &self,
        ctx: &ExecuteContext,
        action: &Action,
    ) -> Result<Effect, ExecutorError> {
        let tool_call: ToolCall = serde_json::from_slice(&action.payload).map_err(|e| {
            ExecutorError::ExecutionFailed(format!("Failed to parse tool call: {e}"))
        })?;

        debug!(tool = %tool_call.tool, "Executing tool via resolver");

        match self.execute_tool(ctx, &tool_call).await {
            Ok(result) => {
                let payload = serde_json::to_vec(&result).map_err(|e| {
                    ExecutorError::ExecutionFailed(format!("Failed to serialize tool result: {e}"))
                })?;
                Ok(Effect::new(
                    action.action_id,
                    EffectKind::Agreement,
                    EffectStatus::Committed,
                    Bytes::from(payload),
                ))
            }
            Err(e) => {
                error!(error = %e, "Tool execution failed");
                let result = ToolResult::failure(&tool_call.tool, e.to_string());
                let payload = serde_json::to_vec(&result).map_err(|e| {
                    ExecutorError::ExecutionFailed(format!("Failed to serialize error result: {e}"))
                })?;
                Ok(Effect::new(
                    action.action_id,
                    EffectKind::Agreement,
                    EffectStatus::Failed,
                    Bytes::from(payload),
                ))
            }
        }
    }

    fn can_handle(&self, action: &Action) -> bool {
        if action.kind != ActionKind::Delegate {
            return false;
        }
        serde_json::from_slice::<ToolCall>(&action.payload).is_ok()
    }

    fn name(&self) -> &'static str {
        "tool_resolver"
    }
}

#[cfg(test)]
mod tests;
