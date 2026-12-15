//! The two-row lists, a channel's MEMBERS and HISTORY, MEMORY, WORKFLOWS
//! and BENCH, paint from their views exactly as from the grid.

use super::fixtures::{agent, seed};
use super::panels::{on_row, same_both_ways};
use crate::shell::tests::{stage, Stage};
use aura_core_types::memory::{MemoryAuthor, MemoryChange, MemoryPayload};
use aura_ui::events::{
    BenchStatus, BenchView, ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary,
    MemoryLog, UiCommand, WorkflowIgnition, WorkflowView,
};
use aura_ui_terminal::{AgentsTab, PaneTab, RecordsTab, SidePanelTab};
use winit::event::MouseButton;

const MEMBERS: PaneTab = PaneTab::Side(SidePanelTab::ChannelMembers);
const HISTORY: PaneTab = PaneTab::Side(SidePanelTab::ChannelHistory);
const MEMORY: PaneTab = PaneTab::Records(RecordsTab::Memory);
const WORKFLOWS: PaneTab = PaneTab::Agents(AgentsTab::Workflows);
const BENCH: PaneTab = PaneTab::Agents(AgentsTab::Bench);

fn open(h: &mut Stage, tab: PaneTab) {
    h.shell.tabs.front_mut().tui.select_pane_tab(tab);
    h.shell.frame(h.now);
}

fn click_row(h: &mut Stage, tab: PaneTab, k: u16) {
    h.shell.pointer_moved(on_row(h, tab, k));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
}

fn hover(h: &mut Stage, tab: PaneTab, k: u16) {
    h.shell.pointer_moved(on_row(h, tab, k));
    h.shell.frame(h.now);
}

fn channel() -> ChannelSummary {
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "a1".into(),
        members: vec![
            agent("a1", "Agent01", 0, None),
            with_title(agent("a2", "Reviewer", 1, None), "Fix parser escapes"),
        ],
        ..ChannelSummary::default()
    }
}

fn with_title(
    mut member: aura_ui::events::AgentSummary,
    title: &str,
) -> aura_ui::events::AgentSummary {
    member.title = Some(title.to_owned());
    member.code = Some("REN3".to_owned());
    member
}

fn open_channel(h: &mut Stage) {
    use super::panels::list_of;
    h.apply([UiCommand::SetChannels(vec![channel()])]);
    let channels = PaneTab::Agents(AgentsTab::Channels);
    open(h, channels);
    let row = list_of(h, channels)
        .rows
        .iter()
        .position(|row| row.item().is_some_and(|item| item.name.contains("zode")));
    click_row(h, channels, u16::try_from(row.unwrap_or(0)).unwrap_or(0));
}

#[test]
fn a_channels_members_paint_from_their_view_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    open(&mut h, MEMBERS);
    same_both_ways("items-members", &mut h);
    hover(&mut h, MEMBERS, 2);
    same_both_ways("items-members-hovered", &mut h);
}

#[test]
fn a_channels_history_paints_from_its_view_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.apply([UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".into(),
        posts: vec![ChannelPostView {
            seq: 1,
            author: ChannelPostAuthor::User,
            text: "Kick off the footer work".into(),
            at_ms: 1_704_200_000_000,
            ..ChannelPostView::default()
        }],
    })]);
    open(&mut h, HISTORY);
    let find = |text| super::panel_docs::find_text(&h, text);
    assert!(find("●  Kick off").is_some(), "the agent rows' dot");
    assert!(find("#  Kick off").is_none() && find("→  Kick off").is_none());
    same_both_ways("items-history", &mut h);
    hover(&mut h, HISTORY, 0);
    same_both_ways("items-history-hovered", &mut h);
}

#[test]
fn memories_paint_from_their_view_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    let ago = aura_core_types::time::now_ms() - 3_600_000;
    let add = MemoryChange::Add {
        id: aura_core_types::MemoryId::generate(),
        text: "The API runs on port 8080".into(),
        tags: vec!["api".into()],
    };
    h.apply([UiCommand::Memories(MemoryLog {
        agent_id: "a1".into(),
        txs: vec![(1, MemoryPayload::new(add, MemoryAuthor::User, None, ago))],
        all: true,
    })]);
    open(&mut h, MEMORY);
    same_both_ways("items-memory", &mut h);
    hover(&mut h, MEMORY, 0);
    same_both_ways("items-memory-hovered", &mut h);
}

#[test]
fn workflows_paint_from_their_view_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    open(&mut h, WORKFLOWS);
    h.shell
        .tabs
        .front_mut()
        .tui
        .show_workflow_rows(vec![WorkflowView {
            id: "wf-1".into(),
            name: "nightly".into(),
            enabled: true,
            ignition: WorkflowIgnition::Schedule,
            ignition_label: "every 1h".into(),
            nodes: 7,
            ..WorkflowView::default()
        }]);
    h.shell.frame(h.now);
    let list = super::panels::list_of(&h, WORKFLOWS);
    let item = list.rows.iter().find_map(|row| row.item()).expect("a row");
    assert_eq!(item.name, "nightly");
    assert_eq!(
        item.end,
        Some(aura_ui_terminal::view::RowEnd::Text("7 nodes".into())),
        "its node count at the right"
    );
    assert_eq!(
        item.second.as_ref().map(|s| s.text.as_str()),
        Some("never run")
    );
    assert!(item.detail.is_none(), "nothing more on its first line");
    assert!(
        super::panel_docs::find_text(&h, "never run").is_some(),
        "painted"
    );
    same_both_ways("items-workflows", &mut h);
    hover(&mut h, WORKFLOWS, 0);
    same_both_ways("items-workflows-hovered", &mut h);
}

#[test]
fn benches_paint_from_their_view_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::BenchList {
        benches: vec![BenchView {
            id: "b1".into(),
            name: "Compare #1".into(),
            title: "fix the parser".into(),
            status: BenchStatus::Done,
            ..BenchView::default()
        }],
    }]);
    open(&mut h, BENCH);
    same_both_ways("items-bench", &mut h);
    hover(&mut h, BENCH, 0);
    same_both_ways("items-bench-hovered", &mut h);
}
