//! QUEUE on the desktop names each entry's agent by its code, as MEMBERS
//! and the chat do: an archived member's own (`RUS515`), and for an agent
//! the app doesn't know, its definition's abbreviation and number
//! (`engineer #30` is `ENG30`), never its name.

use super::queue_menu::channel_queue_stage;
use super::*;
use aura_ui::events::{
    AgentDefinitionSummary, AgentSummary, ChannelSummary, MergeEntryView, MergeQueueView,
    MergeStateView,
};

/// A waiting merge of `branch`, `id`, pushed by the agent `label` names.
fn merge(id: &str, branch: &str, label: &str) -> MergeEntryView {
    MergeEntryView {
        id: id.into(),
        branch: branch.into(),
        head: "a1b2c3d".into(),
        agent: Some(label.into()),
        state: MergeStateView::Queued,
        queued_at: "2026-12-01T12:00:00Z".into(),
        ..MergeEntryView::default()
    }
}

fn definition(name: &str, abbreviation: &str) -> AgentDefinitionSummary {
    AgentDefinitionSummary {
        name: name.into(),
        description: String::new(),
        abbreviation: Some(abbreviation.into()),
        programmed: None,
    }
}

/// `#zode`'s QUEUE with a merge by `rust-engineer #515`, archived from
/// the channel as `RUS515`, and one by `engineer #30`, whom the app
/// doesn't know; the roster abbreviates `engineer` as `ENG`.
fn owners_stage() -> Stage {
    let mut stage = channel_queue_stage(MergeQueueView {
        target: "main".into(),
        entries: vec![
            merge("q2", "aura/old-work", "rust-engineer #515"),
            merge("q1", "aura/new-work", "engineer #30"),
        ],
        ..MergeQueueView::default()
    });
    let member = |id: &str, number: u32, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer #{number}"),
        code: Some(code.into()),
        definition: Some("rust-engineer".into()),
        ..AgentSummary::default()
    };
    // The channel `channel_queue_stage` lists, now with an archived member.
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "a1".into(),
        members: vec![member("a1", 1, "CO1"), member("re37", 37, "RE37")],
        archived_members: vec![member("old", 515, "RUS515")],
        ..ChannelSummary::default()
    };
    stage.shell.commands([
        UiCommand::SetChannels(vec![channel]),
        UiCommand::SetAgentDefinitions(vec![
            definition("rust-engineer", "RUS"),
            definition("engineer", "ENG"),
        ]),
    ]);
    stage.draw();
    stage
}

#[test]
fn each_entrys_agent_shows_its_code_not_its_name() {
    let stage = owners_stage();
    let text = stage.shell.text();
    assert!(text.contains("old-work"), "the queue is shown:\n{text}");
    for code in ["RUS515", "ENG30"] {
        assert!(text.contains(code), "{code}:\n{text}");
    }
    for name in ["rust-engineer #515", "engineer #30"] {
        assert!(!text.contains(name), "no {name}:\n{text}");
    }
}
