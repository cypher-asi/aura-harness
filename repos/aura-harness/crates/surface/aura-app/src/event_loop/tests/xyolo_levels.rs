//! XYOLO, the approval level at which nothing asks and commands are not
//! confined, picked for an agent on this machine and for one on a cloud
//! machine.

use super::held_members::hub_placing;
use super::*;
use aura_ui::mode_command::parse_approval_command;

/// Warnings shown to `agent_id` so far.
fn warnings_for(commands: &mut mpsc::Receiver<UiCommand>, agent_id: AgentId) -> Vec<String> {
    let hex = agent_id.to_hex();
    drain(commands)
        .into_iter()
        .filter_map(|(to, c)| match c {
            UiCommand::ShowWarning(text) if to.as_deref() == Some(hex.as_str()) => Some(text),
            _ => None,
        })
        .collect()
}

fn set_approval(agent: AgentId, name: &str) -> UiEvent {
    UiEvent::SetApproval {
        agent_id: agent.to_hex(),
        level: parse_approval_command(name).unwrap(),
    }
}

#[tokio::test]
async fn xyolo_on_this_machine_unconfines_the_kernel_and_is_recorded() {
    let (fixture, mut commands) = fixture();
    let first = fixture.first;
    {
        let mut b = borrowed(&fixture);
        let links = b.links.clone();
        let mut state = loop_state(&fixture, &mut b);
        handle_ui_event(&mut state, set_approval(first, "xyolo"), &links).await;

        assert_eq!(
            state.hub.permissions_of(first).approval,
            ApprovalLevel::Xyolo
        );
        let kernel = Arc::clone(&state.idle[&first].kernel);
        assert_eq!(kernel.policy().approval(), ApprovalLevel::Xyolo);
        assert!(!kernel.policy().approval().confines_writes());
        let defaults = crate::event_loop::modes::user_defaults(
            state.hub.permissions_of(first),
            &["run_command".to_string(), "write_file".to_string()],
        );
        for tool in ["run_command", "write_file", "some_new_tool"] {
            let state = aura_core_types::resolve_effective_permission(&defaults, None, tool);
            assert_eq!(
                state,
                aura_core_types::ToolState::Allow,
                "{tool} runs without asking"
            );
        }
        let warnings = warnings_for(&mut commands, first);
        assert!(
            warnings.iter().any(|w| w.starts_with("XYOLO")),
            "{warnings:?}"
        );
    }

    let reopened = open_again(&fixture, first);
    let records = reopened.kernel.store().scan_record(first, 0, 100).unwrap();
    let changes: Vec<_> = records
        .iter()
        .filter_map(|entry| entry.tx.mode_change_payload())
        .map(|change| change.to_permissions)
        .collect();
    assert_eq!(changes, [Some("agent/xyolo".to_string())]);
}

#[tokio::test]
async fn an_agent_on_a_cloud_machine_can_be_switched_to_xyolo() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let cloud_dir = TempDir::new().unwrap();
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(hub_placing(member, cloud_dir.path()));
    assert!(
        state.kernel_for(member).is_none(),
        "its kernel is its machine's"
    );
    drain(&mut commands);

    handle_ui_event(&mut state, set_approval(member, "xyolo"), &links).await;
    assert_eq!(
        state.hub.permissions_of(member).approval,
        ApprovalLevel::Xyolo
    );
    let shown: Vec<_> = drain(&mut commands)
        .into_iter()
        .filter(|(to, _)| to.as_deref() == Some(member.to_hex().as_str()))
        .map(|(_, c)| c)
        .collect();
    assert!(
        shown
            .iter()
            .any(|c| matches!(c, UiCommand::SetApproval(ApprovalLevel::Xyolo))),
        "{shown:?}"
    );
    assert!(
        !shown
            .iter()
            .any(|c| matches!(c, UiCommand::ShowError(_) | UiCommand::ShowWarning(_))),
        "its machine already runs as at xyolo: {shown:?}"
    );

    handle_ui_event(&mut state, set_approval(member, "ask"), &links).await;
    assert_eq!(
        state.hub.permissions_of(member).approval,
        ApprovalLevel::Ask
    );
    let warnings = warnings_for(&mut commands, member);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("ask applies once it is back on this machine")),
        "{warnings:?}"
    );
}
