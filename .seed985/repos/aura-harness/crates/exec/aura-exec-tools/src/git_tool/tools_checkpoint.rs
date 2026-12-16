//! The `git_checkpoint` `Tool` impl (R6.3): save the member's unshipped
//! work to the remote as a checkpoint ([`super::checkpoint`]), like
//! `git_ship` but only saving: no branch push, no PR, no merge queue
//! entry.

use async_trait::async_trait;
use aura_core_types::{ToolDefinition, ToolResult};

use super::checkout::{check_tool, Act};
use super::checkpoint::{checkpoint, CheckpointRequest};
use crate::error::ToolError;
use crate::tool::{Tool, ToolContext};

/// The tool's name.
pub const GIT_CHECKPOINT_TOOL_NAME: &str = "git_checkpoint";

/// `git_checkpoint` — save the caller's work as a checkpoint.
pub struct GitCheckpointTool;

#[async_trait]
impl Tool for GitCheckpointTool {
    fn name(&self) -> &str {
        GIT_CHECKPOINT_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: GIT_CHECKPOINT_TOOL_NAME.into(),
            description: "Save your unshipped work (commits, uncommitted and untracked files) to \
                the remote as a private checkpoint, so a machine change can't lose it. Only \
                saves: no branch push, no PR, no merge queue entry. Aura also checkpoints on its \
                own after commits and turns; git_ship is still how work lands."
                .into(),
            input_schema: serde_json::json!({"type": "object", "properties": {}}),
            cache_control: None,
            eager_input_streaming: None,
        }
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        _args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let name = GIT_CHECKPOINT_TOOL_NAME;
        check_tool(ctx, Act::Other).await?;
        let Some(member) = ctx.caller_agent_id else {
            return Ok(ToolResult::failure(
                name,
                "git_checkpoint: no agent to save for",
            ));
        };
        let root = ctx.sandbox.root().to_path_buf();
        let request = CheckpointRequest::new(member.to_hex());
        Ok(match checkpoint(&root, &request).await {
            Ok(saved) => ToolResult::success(
                name,
                serde_json::json!({
                    "saved": true,
                    "checkpoint": saved.sha,
                    "ref": saved.refname,
                    "branch": saved.branch,
                    "unpushed_commits": saved.ahead.len(),
                    "changed_files": saved.dirty.len(),
                    "skipped": saved.skipped,
                    "flagged_secrets": saved.flagged,
                    "unchanged": saved.unchanged,
                })
                .to_string(),
            ),
            Err(failed) => ToolResult::failure(
                name,
                format!(
                    "git_checkpoint: not saved ({}): {}",
                    failed.kind.as_str(),
                    failed.message
                ),
            ),
        })
    }
}
