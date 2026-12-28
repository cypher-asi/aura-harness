//! Channel tools for a coordinator or lead on its own VM. Use the same
//! implementations as a desktop turn, including the inbox, placement and
//! member checks. The cloud link supplies the caller, never the arguments.

use super::{active, AgentHub, AgentId, Arc, HubLink, HubTool, Tool, ToolContext, Value};
use crate::event_loop::{
    channels, inbox, AssignTool, ChannelTasksTool, CloudStatusTool, ManageMembersTool,
    MemberLogTool, QueueRunnerTool, QueueStatusTool, WorkKind, WorkTool,
};
use aura_exec_tools::{Sandbox, ToolConfig};
use aura_ui::PermissionMode;
use serde_json::json;

struct Offered {
    tool: Box<dyn Tool>,
    read_only: bool,
}

impl Offered {
    fn spec(&self) -> HubTool {
        let mut def = self.tool.definition();
        if def.name == crate::agent_definitions::QUEUE_RUNNER_TOOL_NAME {
            def.description = "Check your channel's merge runner and its placement.".into();
            def.input_schema =
                json!({"type":"object","properties":{},"additionalProperties":false});
        }
        HubTool {
            name: def.name,
            description: def.description,
            input_schema: def.input_schema,
            read_only: self.read_only,
            // cloud_status can wait three minutes for the event loop.
            timeout_ms: 190_000,
            node_transfer: None,
        }
    }
}

/// Keep disclosure and execution on one allowlist. No generic kernel,
/// checkout, machine replacement or runner placement operations on this link.
fn offered(hub: &Arc<AgentHub>, caller: AgentId) -> Vec<Offered> {
    if !active(hub, caller) || !channels::runs_members_agent(hub, caller) {
        return Vec::new();
    }
    let link = HubLink::default();
    link.set(hub);
    let mut tools = Vec::new();
    let mut add = |tool: Box<dyn Tool>, read_only| tools.push(Offered { tool, read_only });
    add(Box::new(ChannelTasksTool::new(link.clone())), true);
    add(Box::new(CloudStatusTool::new(link.clone())), true);
    add(Box::new(MemberLogTool::new(link.clone())), true);
    add(
        Box::new(WorkTool::new(link.clone(), WorkKind::UnsavedWork)),
        true,
    );
    add(Box::new(QueueStatusTool::new(link.clone())), true);
    if channels::is_coordinator_agent(hub, caller) {
        add(Box::new(QueueRunnerTool::new(link.clone())), true);
    }
    if hub.mode_of(caller) == PermissionMode::Agent {
        add(Box::new(AssignTool::new(link.clone())), false);
        add(Box::new(ManageMembersTool::new(link)), false);
    }
    tools
}

pub(super) fn tools_for(hub: &Arc<AgentHub>, caller: AgentId) -> Vec<HubTool> {
    offered(hub, caller).iter().map(Offered::spec).collect()
}

pub(super) async fn call(
    hub: &Arc<AgentHub>,
    caller: AgentId,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    let allowed = offered(hub, caller)
        .into_iter()
        .find(|item| item.tool.name() == name)
        .ok_or_else(|| format!("the app runs no tool {name} for this cloud agent"))?;
    if name == crate::agent_definitions::QUEUE_RUNNER_TOOL_NAME && args != json!({}) {
        return Err("queue_runner: placement changes require the controlling desktop".into());
    }
    if !inbox::coordinates(hub, caller).await {
        return Err(format!("{name}: this agent no longer runs an active team"));
    }
    // None of these tools needs filesystem access through the context.
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let sandbox = Sandbox::new(root.path()).map_err(|e| e.to_string())?;
    let mut ctx = ToolContext::new(sandbox, ToolConfig::default());
    ctx.caller_agent_id = Some(caller);
    let result = allowed
        .tool
        .execute(&ctx, args)
        .await
        .map_err(|e| e.to_string())?;
    if !result.ok {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    // Keep structured views as JSON and assignment receipts as plain text.
    Ok(serde_json::from_slice(&result.stdout)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&result.stdout).into_owned())))
}
