//! Recipient-bound transfers for cloud channel members. The hub authenticates
//! the caller; arguments may identify a staging recipient, never a source
//! agent or restore destination. Only restore verifies destination files.

use super::{may_post, ChannelHubTools};
use crate::event_loop::inbox::{member_channel, reach_of};
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_protocol::cloud::HubTool;
use aura_core_types::AgentId;
use aura_engine_cloud::hub::assets;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) const NAME: &str = "private_assets";

pub(super) fn definition() -> HubTool {
    HubTool {
        name: NAME.into(),
        description: "Stage exact Git-ignored workspace files for another reachable cloud member \
            of your channel (128 files, 12 KiB total UTF-8 paths, 32 GiB). Staged is NOT delivered. \
            Give the recipient the bundle_id. Only that recipient can inspect the staged manifest \
            or restore to the same paths on its current machine. Retry the same call after \
            interruption; explicitly restore again after moving. Only a successful restore \
            reports verified destination files."
            .into(),
        input_schema: json!({
            "type": "object", "additionalProperties": false,
            "properties": {
                "action": {"type": "string", "enum": ["stage", "inspect", "restore"]},
                "target": {"type": "string", "description": "Stage only: recipient member's full hex agent ID"},
                "paths": {
                    "type": "array", "description": "Stage only: exact workspace-relative paths",
                    "minItems": 1, "maxItems": 128, "uniqueItems": true,
                    "items": {"type": "string", "minLength": 1}
                },
                "bundle_id": {"type": "string", "description": "Required for inspect and restore"}
            },
            "required": ["action"]
        }),
        read_only: false,
        timeout_ms: 3_600_000,
        node_transfer: None,
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum AssetAction {
    Stage { target: String, paths: Vec<String> },
    Inspect { bundle_id: String },
    Restore { bundle_id: String },
}

pub(super) fn active(hub: &AgentHub, member: AgentId) -> bool {
    lock(&hub.registry)
        .find(member)
        .is_some_and(|agent| !agent.archived && !agent.removed)
}

// Inbox reach can include project peers outside the channel. Require both.
async fn recipient(hub: &Arc<AgentHub>, caller: AgentId, target: &str) -> Result<AgentId, String> {
    let target = AgentId::from_hex(target).map_err(|_| "expected a target member ID")?;
    if caller != target
        && reach_of(hub, caller)
            .await
            .is_some_and(|peers| peers.iter().any(|peer| peer.agent_id == target))
        && active(hub, target)
        && may_post(hub, target)
        && member_channel(hub, caller).is_some_and(|team| member_channel(hub, target) == Some(team))
    {
        return Ok(target);
    }
    Err("target must be another reachable member of your channel".into())
}

impl ChannelHubTools {
    // `caller` comes only from the mesh link, never the arguments.
    pub(super) async fn private_assets(
        &self,
        hub: &Arc<AgentHub>,
        caller: AgentId,
        args: Value,
    ) -> Result<Value, String> {
        let action: AssetAction = serde_json::from_value(args).map_err(|_| {
            "expected only action and target + paths (stage) or bundle_id (inspect/restore)"
        })?;
        let cloud = self.cloud.upgrade().ok_or("the cloud hub is unavailable")?;
        if !may_post(hub, caller) || !active(hub, caller) || !cloud.is_placed(caller) {
            return Err("only an active cloud channel member may use private_assets".into());
        }
        let dir = lock(&hub.registry).data_dir().to_path_buf();
        match action {
            AssetAction::Stage { target, paths } => {
                let target = recipient(hub, caller, &target).await?;
                if !cloud.is_placed(target) {
                    return Err("target must be a cloud member".into());
                }
                let id = assets::stage(&cloud, &dir, caller, target, paths).await?;
                Ok(json!({
                    "status": "staged", "delivered": false,
                    "bundle_id": id, "recipient": target.to_hex()
                }))
            }
            AssetAction::Inspect { bundle_id } => {
                let manifest = assets::inspect(&dir, caller, &bundle_id).await?;
                Ok(json!({
                    "status": "inspect", "bundle_id": bundle_id,
                    "staged_manifest": manifest, "destination_verified": false
                }))
            }
            AssetAction::Restore { bundle_id } => {
                let files = assets::restore(&cloud, &dir, caller, &bundle_id).await?;
                Ok(json!({
                    "status": "restored", "bundle_id": bundle_id,
                    "destination_verified": true, "files": files
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests;
