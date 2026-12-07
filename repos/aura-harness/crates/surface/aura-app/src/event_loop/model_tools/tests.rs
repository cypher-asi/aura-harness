use super::*;

#[test]
fn arguments_map_to_picker_actions_or_refusals() {
    let cases = [
        (ModelToolKind::List, json!({}), Ok(PickerAction::List)),
        (
            ModelToolKind::Select,
            json!({"id": " claude/claude-opus-4-7 "}),
            Ok(PickerAction::Select("claude/claude-opus-4-7".into())),
        ),
        (
            ModelToolKind::Select,
            json!({"id": "default"}),
            Ok(PickerAction::FollowDefault),
        ),
        (ModelToolKind::List, json!({"id": "x"}), Err(())),
        (ModelToolKind::List, json!(null), Err(())),
        (ModelToolKind::Select, json!({}), Err(())),
        (ModelToolKind::Select, json!({"id": "  "}), Err(())),
        (ModelToolKind::Select, json!({"id": 7}), Err(())),
        (
            ModelToolKind::Select,
            json!({"id": "gate", "agent_id": "someone-else"}),
            Err(()),
        ),
    ];
    for (kind, args, expected) in cases {
        let got = kind.action(&args).map_err(|_| ());
        assert_eq!(got, expected, "{kind:?} {args}");
    }
}

#[test]
fn hub_tools_match_the_local_tools_and_only_listing_is_read_only() {
    let local = definitions();
    let hub = hub_tools();
    assert_eq!(hub.len(), local.len());
    for (tool, definition) in hub.iter().zip(&local) {
        assert_eq!(tool.name, definition.name);
        assert_eq!(tool.input_schema, definition.input_schema);
        assert!(is_model_tool(&tool.name));
        assert_eq!(
            tool.read_only,
            tool.name == LIST_MODELS_TOOL_NAME,
            "{}",
            tool.name
        );
        assert!(tool.node_transfer.is_none());
    }
    assert!(!is_model_tool("send_to_agent"));
}

#[test]
fn neither_tool_takes_an_agent_to_act_on() {
    for definition in definitions() {
        let properties = &definition.input_schema["properties"];
        assert!(properties.get("agent_id").is_none(), "{}", definition.name);
        assert_eq!(definition.input_schema["additionalProperties"], false);
    }
}
