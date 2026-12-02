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
//! - **Tools**: only those the backend can back are offered; with
//!   `UnpublishedApi` that is `estimate`, which works locally. So
//!   nothing billable can be submitted until a real backend lands.
//!   Spending limits and the ledger's month limit are checked before
//!   anything that spends is sent, at every approval level.

use super::mask_email;
use crate::context::IntegrationContext;
use crate::error::IntegrationError;
use crate::id::IntegrationId;
use crate::integration::{default_status, HealthReport, Integration, Status};
use crate::manifest::{AuthKind, ConfigField, FieldKind, KeyAuth, Manifest, ToolEffect, ToolSpec};
use async_trait::async_trait;
use aura_exec_tools::render_network::{
    AccessToken, ApiCall, RenderApi, RenderError, RenderOp, RenderSession, SpendLedger,
    SpendLimits, SystemClock, ToolKind, UnpublishedApi, RENDER_NETWORK_TOKEN_ENV,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Where to create a token; shown when Render Network isn't connected.
const TOKEN_HINT: &str = "create one in Render's web app (render.x.io) under Access Tokens with \
     the Scenes, Jobs, Frames and Frame Outputs permissions, not All. Job tools also need API \
     access (Permissions > Request API Access)";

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
        }
    }

    fn session(&self, ctx: &IntegrationContext) -> Result<RenderSession, IntegrationError> {
        let secret = ctx.require_secret(TOKEN_HINT)?;
        let token =
            AccessToken::new(secret.expose()).map_err(|error| bad_token(ctx.id(), &error))?;
        Ok(RenderSession {
            api: Arc::clone(&self.api),
            ledger: Arc::clone(&self.ledger),
            limits: SpendLimits::from_lookup(lookup(ctx)),
            token,
            agent: ctx.caller().unwrap_or("unknown").to_string(),
        })
    }
}

#[async_trait]
impl Integration for RenderNetwork {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn status(&self, ctx: &IntegrationContext) -> Status {
        if let Err(why) = SpendLimits::validate(lookup(ctx)) {
            return Status::Misconfigured { why };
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
        RenderError::Limit { .. } | RenderError::NotPublished { .. } => IntegrationError::Refused {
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
    manifest.config = config_fields();
    manifest.tools = tool_specs(api);
    manifest
}

/// The number fields: key, label and whether it is whole.
const NUMBER_FIELDS: [(&str, &str, bool); 8] = [
    (
        "max_credits_per_job",
        "Most one job may cost (credits, 1 = 1 EUR)",
        false,
    ),
    (
        "max_credits_per_month",
        "Most jobs may cost in a month (credits)",
        false,
    ),
    ("max_frames_per_job", "Most frames in one job", true),
    ("max_gpus", "Most GPUs per node", true),
    (
        "max_vram_gb",
        "Highest minimum VRAM a job may ask for (GB)",
        true,
    ),
    ("ob_score", "Your OctaneBench score, for estimates", false),
    (
        "economy_credits_per_obh",
        "Economy rate (credits per OctaneBench-hour)",
        false,
    ),
    (
        "priority_credits_per_obh",
        "Priority rate (credits per OctaneBench-hour)",
        false,
    ),
];

/// Config field `key`'s default under `limits`; the estimate's inputs
/// have none, since Render publishes no rates.
fn default_of(key: &str, limits: &SpendLimits) -> Option<String> {
    match key {
        "max_credits_per_job" => Some(format!("{:.2}", limits.max_credits_per_job)),
        "max_credits_per_month" => Some(format!("{:.2}", limits.max_credits_per_month)),
        "max_frames_per_job" => Some(limits.max_frames.to_string()),
        "max_gpus" => Some(limits.max_gpus.to_string()),
        "max_vram_gb" => Some(limits.max_vram_gb.to_string()),
        "allowed_tiers" => Some("economy".to_string()),
        "auto_approve" => Some(limits.allow_auto_approve.to_string()),
        _ => None,
    }
}

fn config_fields() -> Vec<ConfigField> {
    let limits = SpendLimits::default();
    let field = |key: &str, label: &str, kind: FieldKind| {
        let mut field = ConfigField::new(key, label, kind);
        field.default = default_of(key, &limits);
        field
    };
    let mut fields: Vec<ConfigField> = NUMBER_FIELDS
        .into_iter()
        .map(|(key, label, integer)| {
            let kind = FieldKind::Number {
                min: Some(0.0),
                max: None,
                integer,
            };
            field(key, label, kind)
        })
        .collect();
    let tiers = ["economy", "priority", "economy,priority"].map(str::to_string);
    let tiers = field(
        "allowed_tiers",
        "Tiers jobs may use",
        FieldKind::Choice(tiers.to_vec()),
    );
    fields.insert(3, tiers);
    let approve = "Let jobs approve frames without review";
    fields.insert(6, field("auto_approve", approve, FieldKind::Bool));
    fields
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
        })
        .collect()
}

const fn effect(kind: ToolKind) -> ToolEffect {
    match kind {
        ToolKind::Read => ToolEffect::Read,
        ToolKind::Write => ToolEffect::Write,
        ToolKind::Spends => ToolEffect::Spends,
    }
}

#[cfg(test)]
mod tests;
