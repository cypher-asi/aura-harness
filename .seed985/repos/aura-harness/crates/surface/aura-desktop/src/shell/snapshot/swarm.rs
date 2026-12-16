//! The SWARM tab of an open channel, drawn by the window as list rows
//! from its pane view (no canvas): the channel's live tree, and a click
//! through the window on a member's row opening its chat; and its graph,
//! switched to from the strip and drawn on the grid.

use super::panel_docs::point_of;
use super::support::snapshot;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{AgentSummary, ChannelSummary, FactoryStage, MemberFactoryView, UiCommand};
use aura_ui::member_card::MemberTaskView;
use aura_ui_terminal::{AgentsTab, ChatTab, PaneTab, SwarmView};
use winit::event::MouseButton;

fn member(id: &str, depth: usize, definition: Option<&str>) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: id.into(),
        code: Some(id.to_uppercase()),
        definition: definition.map(str::to_string),
        depth,
        ..AgentSummary::default()
    }
}

/// Channel `#zode` open with SWARM in front: a coordinator, a lead
/// running a member that builds `Footer` with a subagent, and two
/// archived members.
pub(super) fn swarm_stage() -> Stage {
    let mut stage = stage();
    let building = AgentSummary {
        running: true,
        task: Some(MemberTaskView {
            title: "Footer".into(),
            ..MemberTaskView::default()
        }),
        factory: Some(MemberFactoryView {
            step: None,
            stage: FactoryStage::Building,
            progress: Some((2, 5)),
        }),
        ..member("w1", 1, Some("rust-engineer"))
    };
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "co".into(),
        members: vec![
            member("co", 0, Some("coordinator")),
            member("le", 0, Some("lead")),
            building,
            member("s1", 2, None),
        ],
        archived_members: vec![member("x1", 0, None), member("x2", 0, None)],
        ..ChannelSummary::default()
    };
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.shell.frame(stage.now);
    let swarm = PaneTab::Chat(ChatTab::Swarm);
    let tab = stage.shell.chrome.spot(swarm).expect("the tab is drawn");
    stage.drag(tab, tab);
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), ChatTab::Swarm);
    stage
}

#[test]
fn the_window_draws_the_tree_as_list_rows() {
    let mut stage = swarm_stage();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.hosted_canvas(), None, "no canvas");
    assert!(
        tui.pane_views()
            .iter()
            .any(|view| view.tab == PaneTab::Chat(ChatTab::Swarm)),
        "SWARM is a pane view"
    );
    let screen = stage.screen();
    assert!(screen.contains("#zode"), "{screen}");
    assert!(screen.contains("Footer · building 2/5"), "{screen}");
    assert!(screen.contains("ARCHIVED"), "{screen}");
    snapshot("swarm", &mut stage);
}

#[test]
fn a_click_through_the_window_on_graph_shows_the_machines() {
    let mut stage = swarm_stage();
    let at = point_of(&stage, "Graph");
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.swarm_view(), SwarmView::Graph);
    assert_eq!(tui.hosted_canvas(), None, "drawn on the grid");
    let screen = stage.screen();
    assert!(screen.contains("this computer"), "{screen}");
    assert!(screen.contains("working"), "{screen}");
    let tui = &stage.shell.tabs.front().tui;
    let swarm = PaneTab::Chat(ChatTab::Swarm);
    let lists = (tui.pane_views().iter()).filter(|view| view.tab == swarm);
    assert_eq!(lists.count(), 1, "the strip alone: the list is gone");
}

#[test]
fn a_click_through_the_window_on_a_members_row_opens_its_chat() {
    let mut stage = swarm_stage();
    let at = point_of(&stage, "Footer · building");
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.chat_tab(), ChatTab::Chat, "the member's chat shows");
}
