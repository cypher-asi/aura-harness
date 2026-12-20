use super::*;

#[test]
fn neither_tool_takes_arguments_so_neither_can_name_another_agent() {
    for kind in ModeToolKind::ALL {
        assert_eq!(kind.check_args(&json!({})), Ok(()), "{kind:?}");
        assert_eq!(kind.check_args(&json!(null)), Ok(()), "{kind:?}");
        for refused in [
            json!({"agent_id": "someone-else"}),
            json!("plan"),
            json!([]),
        ] {
            let why = kind.check_args(&refused).unwrap_err();
            assert!(why.contains("takes no arguments"), "{kind:?}: {why}");
        }
        let schema = kind.definition().input_schema;
        assert_eq!(schema["properties"], json!({}));
        assert_eq!(schema["additionalProperties"], false);
    }
}

#[test]
fn hub_tools_match_the_local_tools_and_no_node_gates_them() {
    let local = definitions();
    let hub = hub_tools();
    assert_eq!(hub.len(), local.len());
    for (tool, definition) in hub.iter().zip(&local) {
        assert_eq!(tool.name, definition.name);
        assert_eq!(tool.input_schema, definition.input_schema);
        assert!(is_mode_tool(&tool.name));
        assert!(
            tool.read_only,
            "{}: a node in plan mode must let it out",
            tool.name
        );
        assert!(tool.node_transfer.is_none());
    }
    assert!(!is_mode_tool("select_model"));
}

#[test]
fn plan_mode_lets_both_tools_through_the_kernels_mode_gate() {
    use aura_core_types::{AgentMode, DefaultModeGate, ModeGate, ToolCall};
    for definition in definitions() {
        let call = ToolCall::new(&definition.name, json!({}));
        let action = aura_agent_kernel::gated_action(&call);
        let plan = DefaultModeGate.check(AgentMode::Plan, action);
        assert!(plan.is_ok(), "{} in plan mode: {plan:?}", definition.name);
    }
}
