//! Tests of how modes and approval levels resolve tools.

use super::*;

fn names(tools: &[&str]) -> Vec<String> {
    tools.iter().map(|t| (*t).to_string()).collect()
}

fn states(permissions: Permissions, tools: &[&str]) -> impl Fn(&str) -> ToolState {
    let defaults = user_defaults(permissions, &names(tools));
    move |tool| aura_core_types::resolve_effective_permission(&defaults, None, tool)
}

const TOOLS: &[&str] = &[
    "read_file",
    "write_file",
    "edit_file",
    "run_command",
    "task",
    "todo_write",
    JOB_KILL_TOOL_NAME,
];

#[test]
fn ask_asks_for_everything_but_reads() {
    let state = states(
        Permissions::new(PermissionMode::Agent, ApprovalLevel::Ask),
        TOOLS,
    );
    assert_eq!(state("read_file"), ToolState::Allow);
    assert_eq!(state("todo_write"), ToolState::Allow);
    assert_eq!(state(JOB_KILL_TOOL_NAME), ToolState::Allow);
    assert_eq!(state("write_file"), ToolState::Ask);
    assert_eq!(state("run_command"), ToolState::Ask);
    assert_eq!(state("task"), ToolState::Ask);
    assert_eq!(state("mcp_unknown"), ToolState::Ask);
}

#[test]
fn the_memory_tools_never_ask_and_plan_mode_keeps_them() {
    let memory = ["remember", "edit_memory", "forget", "recall"];
    for approval in [ApprovalLevel::Ask, ApprovalLevel::Strict] {
        let state = states(Permissions::new(PermissionMode::Agent, approval), &memory);
        for tool in memory {
            assert_eq!(state(tool), ToolState::Allow, "{tool} under {approval:?}");
        }
    }
    for tool in memory {
        let call = aura_core_types::ToolCall::new(tool, serde_json::json!({}));
        let action = aura_agent_kernel::gated_action(&call);
        let plan = aura_core_types::ModeGate::check(
            &aura_core_types::DefaultModeGate,
            aura_core_types::AgentMode::Plan,
            action,
        );
        assert!(plan.is_ok(), "{tool} in plan mode: {plan:?}");
    }
}

#[test]
fn strict_also_asks_before_stopping_a_job() {
    let state = states(
        Permissions::new(PermissionMode::Agent, ApprovalLevel::Strict),
        TOOLS,
    );
    assert_eq!(state("read_file"), ToolState::Allow);
    assert_eq!(state("todo_write"), ToolState::Allow);
    assert_eq!(state(JOB_KILL_TOOL_NAME), ToolState::Ask);
    assert_eq!(state("edit_file"), ToolState::Ask);
    assert_eq!(state("run_command"), ToolState::Ask);
}

#[test]
fn yolo_asks_nothing_when_commands_are_confined() {
    let state = states(
        Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo),
        TOOLS,
    );
    assert_eq!(state("write_file"), ToolState::Allow);
    assert_eq!(state("task"), ToolState::Allow);
    let command = if commands_confinable() {
        ToolState::Allow
    } else {
        ToolState::Ask
    };
    assert_eq!(state("run_command"), command);
}

#[test]
fn permissions_are_named_mode_slash_level() {
    assert_eq!(
        Permissions::new(PermissionMode::Plan, ApprovalLevel::Strict).name(),
        "plan/strict"
    );
    assert_eq!(Permissions::default().name(), "agent/ask");
}

/// Classes as the integrations service gives them for Runpod.
fn integration_classes() -> BTreeMap<String, ToolModeClass> {
    [
        ("runpod_list_pods", ToolModeClass::Invoke),
        ("runpod_create_pod", ToolModeClass::Network),
        ("runpod_terminate_pod", ToolModeClass::Network),
    ]
    .into_iter()
    .map(|(tool, class)| (tool.to_string(), class))
    .collect()
}

#[test]
fn integration_reads_run_without_asking_and_the_rest_ask() {
    let classes = integration_classes();
    let state = |permissions, tool: &str| {
        let defaults = user_defaults_with(permissions, &names(TOOLS), &classes);
        aura_core_types::resolve_effective_permission(&defaults, None, tool)
    };
    let ask = Permissions::new(PermissionMode::Agent, ApprovalLevel::Ask);
    assert_eq!(state(ask, "runpod_list_pods"), ToolState::Allow);
    assert_eq!(state(ask, "runpod_create_pod"), ToolState::Ask);
    assert_eq!(state(ask, "runpod_terminate_pod"), ToolState::Ask);
    let strict = Permissions::new(PermissionMode::Agent, ApprovalLevel::Strict);
    // Reads don't ask under strict either, as `read_file` doesn't.
    assert_eq!(state(strict, "runpod_list_pods"), ToolState::Allow);
    assert_eq!(state(strict, "runpod_create_pod"), ToolState::Ask);
    let plan = Permissions::new(PermissionMode::Plan, ApprovalLevel::Ask);
    assert_eq!(state(plan, "runpod_list_pods"), ToolState::Allow);
}

#[test]
fn the_mode_gate_lets_integration_reads_into_plan_mode_only() {
    use aura_agent_kernel::{Policy, PolicyConfig};
    use aura_core_types::{ActionKind, Proposal, ToolCall};
    let policy = Policy::new(
        PolicyConfig::default()
            .with_mode(aura_core_modes::AgentMode::Plan)
            .with_tool_classes(integration_classes()),
    );
    let allowed = |tool: &str| {
        let call = ToolCall::new(tool, serde_json::json!({}));
        let payload = serde_json::to_vec(&call).unwrap();
        policy
            .check(&Proposal::new(
                ActionKind::Delegate,
                bytes::Bytes::from(payload),
            ))
            .allowed
    };
    assert!(allowed("runpod_list_pods"));
    assert!(!allowed("runpod_create_pod"));
    assert!(!allowed("runpod_terminate_pod"));
}

#[test]
fn leaving_plan_mode_asks_where_calls_ask_and_entering_it_never_does() {
    use crate::event_loop::mode_tools::{ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME};
    let tools = [ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME];
    for approval in [ApprovalLevel::Ask, ApprovalLevel::Strict] {
        let state = states(Permissions::new(PermissionMode::Plan, approval), &tools);
        assert_eq!(state(ENTER_PLAN_MODE_TOOL_NAME), ToolState::Allow);
        assert_eq!(
            state(EXIT_PLAN_MODE_TOOL_NAME),
            ToolState::Ask,
            "{approval:?}: the user's answer is their go for the plan"
        );
    }
    // A channel member works at yolo: nobody has to let it out.
    for approval in [ApprovalLevel::Yolo, ApprovalLevel::Xyolo] {
        let plan = Permissions::new(PermissionMode::Plan, approval);
        for tool in tools {
            let state = tool_state(plan, tool, &BTreeMap::new());
            assert_eq!(state, ToolState::Allow, "{tool} at {approval:?}");
        }
    }
}

#[test]
fn xyolo_asks_nothing_even_where_commands_cant_be_confined() {
    let permissions = Permissions::new(PermissionMode::Agent, ApprovalLevel::Xyolo);
    let state = states(permissions, TOOLS);
    for tool in TOOLS.iter().copied().chain(["mcp_unknown"]) {
        assert_eq!(state(tool), ToolState::Allow, "{tool}");
    }
    assert_eq!(
        tool_state(permissions, "run_command", &BTreeMap::new()),
        ToolState::Allow
    );
    assert_eq!(permissions.name(), "agent/xyolo");
}

#[test]
fn a_cloud_agent_hears_its_machine_runs_as_at_xyolo_below_it() {
    assert_eq!(machine_note(ApprovalLevel::Xyolo), None);
    for level in [
        ApprovalLevel::Yolo,
        ApprovalLevel::Ask,
        ApprovalLevel::Strict,
    ] {
        let note = machine_note(level).unwrap();
        assert!(note.contains(&format!("{level} applies once")), "{note}");
    }
}
