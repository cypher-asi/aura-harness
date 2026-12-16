//! The tools a session offers its model: what its run request and the
//! node's catalog allow, the integration tools its hub runs (C2), and
//! the tools every turn adds.

use crate::gateway::session::{Session, WsContext};
use aura_core_types::{AgentToolPermissions, ToolState, UserToolDefaults};
use aura_model::ToolDefinition;

pub(in crate::gateway::session) fn populate_tool_definitions(
    session: &mut Session,
    ctx: &WsContext,
) {
    let user_default = ctx
        .store
        .get_user_tool_defaults(&session.user_id)
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut tools: Vec<ToolDefinition> = crate::tool_permissions::effective_tool_definitions(
        &ctx.catalog,
        &ctx.tool_config,
        &session.installed_tools,
        &session.installed_integrations,
        &user_default,
        session.tool_permissions.as_ref(),
        Some(&session.agent_permissions),
    )
    .into_iter()
    .map(|(definition, _state)| definition)
    .collect();
    if ctx.hub_calls.is_some() {
        let permissions = (&user_default, session.tool_permissions.as_ref());
        add_hub_tools(&mut tools, &session.hub_tools, permissions);
    }
    session.tool_definitions = tools;
}

/// `hub_tools` added to `tools`, but for one turned off for the agent or
/// a name already offered.
fn add_hub_tools(
    tools: &mut Vec<ToolDefinition>,
    hub_tools: &[aura_core_protocol::cloud::HubTool],
    (user_default, agent_override): (&UserToolDefaults, Option<&AgentToolPermissions>),
) {
    for tool in hub_tools {
        let state =
            aura_core_types::resolve_effective_permission(user_default, agent_override, &tool.name);
        if state == ToolState::Deny || tools.iter().any(|t| t.name == tool.name) {
            continue;
        }
        tools.push(ToolDefinition::new(
            &tool.name,
            &tool.description,
            tool.input_schema.clone(),
        ));
    }
}

/// The tools a turn of `session` is offered: the session's, the memory
/// tools, the preview tools on a cloud node (`previews`), and `load_skill`
/// when its skills are listed rather than pasted in.
pub(super) fn turn_tools(
    session: &Session,
    has_skills: bool,
    previews: bool,
) -> Vec<ToolDefinition> {
    let mut tools = session.tool_definitions.clone();
    let previews = previews.then(aura_exec_tools::preview::preview_tool_definitions);
    let kept = aura_exec_tools::memory::memory_tool_definitions();
    for tool in kept.into_iter().chain(previews.into_iter().flatten()) {
        if !tools.iter().any(|t| t.name == tool.name) {
            tools.push(tool);
        }
    }
    let name = aura_exec_tools::skills::LOAD_SKILL_TOOL_NAME;
    if has_skills && !tools.iter().any(|t| t.name == name) {
        tools.push(aura_exec_tools::skills::load_skill_definition());
    }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_protocol::cloud::HubTool;
    use std::collections::BTreeMap;

    fn hub_tool(name: &str) -> HubTool {
        HubTool {
            name: name.to_string(),
            description: "Runpod integration: d".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
            read_only: true,
            timeout_ms: 45_000,
            node_transfer: None,
        }
    }

    #[test]
    fn hub_tools_join_the_offer_unless_turned_off_or_taken() {
        let mut tools = vec![ToolDefinition::new(
            "runpod_list_pods",
            "already",
            serde_json::json!({}),
        )];
        let off = AgentToolPermissions {
            per_tool: BTreeMap::from([("runpod_stop_pod".to_string(), ToolState::Deny)]),
        };
        let hub = [
            hub_tool("runpod_list_pods"),
            hub_tool("runpod_stop_pod"),
            hub_tool("runpod_gpu_types"),
        ];
        add_hub_tools(&mut tools, &hub, (&UserToolDefaults::default(), Some(&off)));
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["runpod_list_pods", "runpod_gpu_types"]);
        assert_eq!(tools[0].description, "already");
    }
}
