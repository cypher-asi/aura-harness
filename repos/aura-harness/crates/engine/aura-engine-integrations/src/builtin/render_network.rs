//! Render Network: GPU render jobs (Blender Cycles, Octane, Redshift)
//! paid in prepaid Render Credits. Not Render, the hosting service.
//!
//! The tools live in `aura_exec_tools::render_network`; this adapter
//! gives them the integration model's token, config, caller and time
//! limits. Design: `docs/render-network-and-vault.md`, phase R1.
//!
//! - **Token**: a scoped access token from Render's web app (Access
//!   Tokens), never the OTOY username and password. The stored one, else
//!   `RENDER_NETWORK_TOKEN`. It never goes to a cloud machine
//!   ([`crate::CloudDelivery::Never`]).
//! - **The backend**: Render's job API is approval-only and its
//!   reference isn't public, so [`RenderNetwork::new`] uses
//!   `UnpublishedApi`, which makes no call. [`RenderNetwork::with_api`]
//!   is where a client speaking Render's API plugs in.
//! - **Test**: Render's account call when the backend can make it.
//!   Until then only the token's shape is checked, and the report says
//!   it wasn't checked with Render: for this integration a passing Test
//!   does not yet prove the token works.
//! - **No key**: every tool and Test fails at once with "Render API key
//!   not set", and the status says the same; nothing waits on Render.
//! - **Tools**: only those the backend can back are offered; with
//!   `UnpublishedApi` that is `estimate`, which works locally. So
//!   nothing billable can be submitted until a real backend lands.
//!   Spending limits and the ledger's month limit are checked before
//!   anything that spends is sent, at every approval level.
//! - **Transfers** (phase R2): `upload_scene` and `download_outputs`
//!   read and write only in the calling agent's workspace
//!   ([`IntegrationContext::workspace`]) and run in the background on
//!   the hub's [`Transfers`], which the app tells when one ends.
//! - **Cloud agents** (phase R4): the tools run on the hub
//!   ([`CloudTools::OnHub`]); the transfers run on the machine
//!   ([`ToolSpec::on_node`]), which asks the hub only for presigned URLs.

use super::mask_email;
use crate::context::IntegrationContext;
use crate::error::IntegrationError;
use crate::id::IntegrationId;
use crate::integration::{default_status, HealthReport, Integration, Status};
use crate::manifest::{
    AuthKind, CloudTools, KeyAuth, Manifest, NodeTransfer, ToolEffect, ToolSpec,
};
use async_trait::async_trait;
use aura_exec_tools::render_network::transfer::{TransferLimits, Transfers};
use aura_exec_tools::render_network::{
    AccessToken, ApiCall, RenderApi, RenderError, RenderOp, RenderSession, SpendLedger,
    SpendLimits, SystemClock, ToolKind, UnpublishedApi, RENDER_NETWORK_TOKEN_ENV,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Where to create a token; shown when Render Network isn't connected.
const TOKEN_HINT: &str = "create one in Render's web app (render.x.io) under Access Tokens with \
     the Scenes, Jobs, Frames and Frame Outputs permissions, not All. Job tools also need API \
     access (Permissions > Request API Access)";

mod config;

/// What every call says when no token is stored or in the environment.
const NO_KEY: &str = "Render API key not set: create an access token in Render's web app \
     (render.x.io) under Access Tokens with the Scenes, Jobs, Frames and Frame Outputs \
     permissions, not All, and paste it under Integrations > Render Network > Connect, or set \
     RENDER_NETWORK_TOKEN";

/// Time limit of every tool: a spending check makes a few calls before
/// the one that spends.
const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

/// What Test says while Render's API reference isn't published.
const UNCHECKED: &str = "token accepted, not checked with Render: its API reference isn't \
     published yet";

/// The Render Network integration.
pub struct RenderNetwork {
    manifest: Manifest,
    api: Arc<dyn RenderApi>,
    ledger: Arc<SpendLedger>,
    transfers: Arc<Transfers>,
}

impl RenderNetwork {
    /// Render Network with the shipped backend, keeping its spend ledger
    /// in the file `ledger` (in memory without one; the hub's is
    /// `LEDGER_FILE` in the integrations folder).
    #[must_use]
    pub fn new(ledger: Option<PathBuf>) -> Self {
        let clock = Arc::new(SystemClock);
        let ledger = match ledger {
            Some(path) => SpendLedger::at(path, clock),
            None => SpendLedger::in_memory(clock),
        };
        Self::with_api(Arc::new(UnpublishedApi), Arc::new(ledger))
    }

    /// Render Network on `api`, recording jobs in `ledger`.
    #[must_use]
    pub fn with_api(api: Arc<dyn RenderApi>, ledger: Arc<SpendLedger>) -> Self {
        Self {
            manifest: manifest(api.as_ref()),
            api,
            ledger,
            transfers: Arc::new(Transfers::new(reqwest::Client::new())),
        }
    }

    /// The same, running transfers on `transfers`: the app's, which it
    /// tells the agents about when they end.
    #[must_use]
    pub fn with_transfers(mut self, transfers: Arc<Transfers>) -> Self {
        self.transfers = transfers;
        self
    }

    fn session(&self, ctx: &IntegrationContext) -> Result<RenderSession, IntegrationError> {
        let secret = ctx.require_secret(NO_KEY)?;
        let token =
            AccessToken::new(secret.expose()).map_err(|error| bad_token(ctx.id(), &error))?;
        Ok(RenderSession {
            api: Arc::clone(&self.api),
            ledger: Arc::clone(&self.ledger),
            limits: SpendLimits::from_lookup(lookup(ctx)),
            token,
            agent: ctx.caller().unwrap_or("unknown").to_string(),
            workspace: ctx.workspace().map(Path::to_path_buf),
            from_cloud: ctx.from_cloud(),
            transfers: Arc::clone(&self.transfers),
            transfer_limits: TransferLimits::from_lookup(lookup(ctx)),
        })
    }
}

#[async_trait]
impl Integration for RenderNetwork {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn status(&self, ctx: &IntegrationContext) -> Status {
        let valid =
            SpendLimits::validate(lookup(ctx)).and_then(|()| TransferLimits::validate(lookup(ctx)));
        if let Err(why) = valid {
            return Status::Misconfigured { why };
        }
        if ctx.secret().is_none() {
            return Status::NotConnected {
                hint: NO_KEY.to_string(),
            };
        }
        default_status(&self.manifest, ctx)
    }

    async fn health(&self, ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        let session = self.session(ctx)?;
        if !self.api.supports(ApiCall::Account) {
            return Ok(HealthReport::new(UNCHECKED)
                .with_detail("job tools wait on Render's API access; estimates work now"));
        }
        let account = session
            .api
            .account(&session.token)
            .await
            .map_err(|error| integration_error(ctx.id(), "test", &error))?;
        let balance = account.balance_credits.map_or_else(
            || "balance unknown".to_string(),
            |b| format!("{b:.2} credits"),
        );
        let report = HealthReport::new(format!("account {}, {balance}", account.id));
        Ok(match account.email.as_deref() {
            Some(email) => report.with_detail(mask_email(email)),
            None => report,
        })
    }

    async fn call_tool(
        &self,
        ctx: &IntegrationContext,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, IntegrationError> {
        let op = RenderOp::from_name(tool)
            .filter(|_| self.manifest.tool(tool).is_some())
            .ok_or_else(|| IntegrationError::UnknownTool {
                id: ctx.id().clone(),
                tool: tool.to_string(),
            })?;
        let session = self.session(ctx)?;
        ctx.timed(async {
            session
                .call(op, &args)
                .await
                .map_err(|error| integration_error(ctx.id(), tool, &error))
        })
        .await
    }
}

/// Config values by key, as [`SpendLimits::from_lookup`] reads them.
fn lookup(ctx: &IntegrationContext) -> impl Fn(&str) -> Option<String> + '_ {
    |key| ctx.config(key).map(str::to_string)
}

fn bad_token(id: &IntegrationId, error: &RenderError) -> IntegrationError {
    IntegrationError::BadConfig {
        id: id.clone(),
        key: "connect".to_string(),
        message: error.to_string(),
    }
}

/// The integration error for a Render failure. Messages are the tools'
/// own, which never carry the token.
fn integration_error(id: &IntegrationId, tool: &str, error: &RenderError) -> IntegrationError {
    let message = error.to_string();
    match *error {
        RenderError::InvalidToken { .. } => bad_token(id, error),
        RenderError::InvalidArgs { .. } => IntegrationError::BadArgs {
            id: id.clone(),
            tool: tool.to_string(),
            message,
        },
        RenderError::Limit { .. }
        | RenderError::TransferLimit { .. }
        | RenderError::NotPublished { .. } => IntegrationError::Refused {
            id: id.clone(),
            reason: message,
        },
        RenderError::Unauthorized { status, .. } | RenderError::Api { status, .. } => {
            IntegrationError::Http {
                id: id.clone(),
                status,
                message,
            }
        }
        RenderError::Timeout { .. } | RenderError::Unreachable { .. } => {
            IntegrationError::Network {
                id: id.clone(),
                message,
            }
        }
        RenderError::NotFound { .. }
        | RenderError::BadResponse { .. }
        | RenderError::Ledger { .. } => IntegrationError::Other {
            id: id.clone(),
            message,
        },
    }
}

fn manifest(api: &dyn RenderApi) -> Manifest {
    let mut manifest = Manifest::new(IntegrationId::builtin("render-network"), "Render Network");
    manifest.icon = "◈".to_string();
    manifest.description =
        "GPU render jobs (Cycles, Octane, Redshift) paid in Render Credits".to_string();
    manifest.provides = vec![
        "GPU render jobs".to_string(),
        "cost estimates".to_string(),
        "spend limits".to_string(),
    ];
    manifest.auth = AuthKind::ApiKey(KeyAuth {
        label: "Access token".to_string(),
        env: vec![RENDER_NETWORK_TOKEN_ENV.to_string()],
        hint: TOKEN_HINT.to_string(),
    });
    manifest.config = config::config_fields();
    manifest.tools = tool_specs(api);
    // Phase R4: cloud agents get the tools, run on the hub with its
    // token, limits and ledger; transfers run on the machine with the
    // presigned URLs the hub asks Render for.
    manifest.cloud_tools = CloudTools::OnHub;
    manifest
}

/// One spec per tool `api` can back, described under the default limits.
fn tool_specs(api: &dyn RenderApi) -> Vec<ToolSpec> {
    let limits = SpendLimits::default();
    RenderOp::ALL
        .into_iter()
        .filter(|op| op.is_backed_by(api))
        .map(|op| ToolSpec {
            name: op.name().to_string(),
            description: op.description(&limits),
            input_schema: op.input_schema(),
            effect: effect(op.kind()),
            timeout: Some(TOOL_TIMEOUT),
            on_node: on_node(op),
        })
        .collect()
}

/// Which tools a cloud machine runs itself: the transfers.
const fn on_node(op: RenderOp) -> Option<NodeTransfer> {
    match op {
        RenderOp::UploadScene => Some(NodeTransfer::Upload),
        RenderOp::DownloadOutputs => Some(NodeTransfer::Download),
        RenderOp::TransferStatus => Some(NodeTransfer::Status),
        _ => None,
    }
}

const fn effect(kind: ToolKind) -> ToolEffect {
    match kind {
        ToolKind::Read => ToolEffect::Read,
        ToolKind::Write => ToolEffect::Write,
        ToolKind::Spends => ToolEffect::Spends,
    }
}

#[cfg(test)]
mod cloud_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;
