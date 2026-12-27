//! The coordinator's landing lease commands: `queue_lease`, the lease of
//! its channel's queue in detail ([`QueueLeaseTool`], read-only), and
//! `queue_release_lease`, the release of a lease whose holder stopped
//! renewing it ([`QueueReleaseLeaseTool`]).
//!
//! ## Invariants
//!
//! - Only a channel's coordinator releases its channel's lease, found by
//!   the caller's id; a lead reads it, as it reads `queue_status`.
//! - A release always says why (`reason`), and is refused while the
//!   holder is alive, whether it tests or idles: there is no force. The
//!   refusal says why, and when the holder would count as stale.

pub(crate) mod view;

#[cfg(test)]
mod tests;

use super::{coordinated_channel, scope, HubLink};
use crate::agent_definitions::{QUEUE_LEASE_TOOL_NAME, QUEUE_RELEASE_LEASE_TOOL_NAME};
use crate::event_loop::factory::service::lease::{channel_lease, channel_release_lease, LeaseRead};
use async_trait::async_trait;
use aura_core_types::{ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde_json::json;

/// `queue_lease`'s definition.
#[must_use]
pub(crate) fn lease_definition() -> ToolDefinition {
    ToolDefinition::new(
        QUEUE_LEASE_TOOL_NAME,
        "Read the landing lease of your channel's merge queue: the one queue (this hub, an \
         earlier session of it, or the cloud runner) that may land. Gives its holder and who \
         that is (holder_is), epoch, renewed_at and minutes_since_renewal (reader TTL estimates, null when unknown), expires_at, \
         free_from (when another queue may take it unless renewed), standing (live: renewed \
         within 4 minutes; stale: its holder stopped; expired: free to take), releasable and \
         why_not, the entries under test, since when the queue has waited on that holder, \
         the runner, and the releases made by hand, newest first. Read-only.",
        json!({"type": "object", "properties": {}, "additionalProperties": false}),
    )
}

/// `queue_release_lease`'s definition.
#[must_use]
pub(crate) fn release_definition() -> ToolDefinition {
    ToolDefinition::new(
        QUEUE_RELEASE_LEASE_TOOL_NAME,
        "Release the landing lease of your channel's merge queue when its holder stopped \
         renewing it (queue_lease says stale), so the next run starts at once instead of \
         waiting for it to run out. Normally refused while the holder is alive, testing or not, and \
         when the lease is already free; it says why. The release is recorded with you and \
         your reason, shown on the QUEUE tab, and told to the owners of the waiting entries. \
         Only on explicit operator request, pass force_revision from queue_lease to take over \
         another desktop's live lease locally. A changed revision or cloud holder is refused.",
        json!({
            "type": "object",
            "required": ["reason"],
            "properties": {"force_revision": {"type":"string", "description":"Exact queue_lease revision for operator-requested immediate desktop takeover only."}, "reason": {"type": "string", "description": "Why, as the QUEUE tab and the entries' owners see it."}},
            "additionalProperties": false
        }),
    )
}

/// The reason `args` give, trimmed; `None` when missing or blank.
pub(crate) fn reason_of(args: &serde_json::Value) -> Option<String> {
    args.get("reason")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map(str::to_string)
}

/// `queue_lease`.
pub struct QueueLeaseTool {
    link: HubLink,
}

impl QueueLeaseTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for QueueLeaseTool {
    fn name(&self) -> &str {
        QUEUE_LEASE_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        lease_definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        _args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let name = QUEUE_LEASE_TOOL_NAME;
        let (_, channel) = match scope(&self.link, ctx, name).await {
            Ok(found) => found,
            Err(why) => return Ok(ToolResult::failure(name, why)),
        };
        let answer = match channel_lease(&channel).await {
            LeaseRead::NoQueue => {
                json!({"lease": null, "why": "this channel's project has no merge queue yet"})
            }
            LeaseRead::Unleased => json!({
                "lease": null,
                "why": "this channel's queue lands on this computer alone, without a landing lease"
            }),
            LeaseRead::Read(read) => view::lease_json(&read),
        };
        Ok(ToolResult::success(name, answer.to_string()))
    }
}

/// `queue_release_lease`.
pub struct QueueReleaseLeaseTool {
    link: HubLink,
}

impl QueueReleaseLeaseTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for QueueReleaseLeaseTool {
    fn name(&self) -> &str {
        QUEUE_RELEASE_LEASE_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        release_definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let name = QUEUE_RELEASE_LEASE_TOOL_NAME;
        let reason = reason_of(&args)
            .ok_or_else(|| ToolError::InvalidArguments(format!("{name}: say why in `reason`")))?;
        let force = args
            .get("force_revision")
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| ToolError::InvalidArguments("expected a lease revision".into()))
            })
            .transpose()?;
        let refused = || {
            ToolResult::failure(
                name,
                format!("{name}: only a channel's coordinator releases its queue's lease"),
            )
        };
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            return Ok(refused());
        };
        let Some(channel) = coordinated_channel(&hub, caller).await else {
            return Ok(refused());
        };
        let by = crate::event_loop::subagents::lock(&hub.registry)
            .find(caller)
            .map_or_else(|| "the coordinator".to_string(), |agent| agent.name.clone());
        Ok(
            match channel_release_lease(&channel, &by, Some(caller), &reason, force).await {
                Err(why) => ToolResult::failure(name, why),
                Ok(Err(refused)) => ToolResult::failure(name, format!("not released: {refused}")),
                Ok(Ok(release)) => ToolResult::success(
                    name,
                    json!({
                        "done": format!(
                            "released the landing lease {} held (epoch {}); the next run starts now",
                            release.holder, release.epoch
                        ),
                        "release": view::release_json(&release),
                    })
                    .to_string(),
                ),
            },
        )
    }
}
