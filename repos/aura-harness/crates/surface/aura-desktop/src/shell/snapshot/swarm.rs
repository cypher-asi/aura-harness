//! The SWARM tab of an open channel, drawn by the window on the shared
//! canvas: its objects and edges over the blank cells, and dragged and
//! wheeled through the same pointer calls as the GRAPH tab.

use super::support::snapshot;
use crate::geom::Point;
use crate::shell::tests::{stage, Stage};
use crate::tab_bar;
use aura_ui::events::{AgentSummary, ChannelSummary, UiCommand};
use aura_ui_terminal::{AgentsTab, ChatTab, PaneTab};
use winit::event::{MouseButton, MouseScrollDelta};

fn member(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: name.into(),
        code: Some(id.to_uppercase()),
        ..AgentSummary::default()
    }
}

/// Channel `#zode` open with SWARM in front: a coordinator, three
/// workers, two archived members.
pub(super) fn swarm_stage() -> Stage {
    let mut stage = stage();
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "co".into(),
        members: vec![
            member("co", "coordinator"),
            member("w1", "rust-engineer #1"),
            member("w2", "rust-engineer #2"),
            member("w3", "rust-engineer #3"),
        ],
        archived_members: vec![member("x1", "done #1"), member("x2", "done #2")],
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

fn pan(stage: &Stage) -> (f32, f32) {
    stage.shell.tabs.front().tui.swarm().viewport().pan()
}

#[test]
fn the_window_draws_the_swarm_and_pans_it_by_the_pixel() {
    let mut stage = swarm_stage();
    let tui = &stage.shell.tabs.front().tui;
    let area = tui.swarm_canvas().expect("the window draws the swarm");
    assert_eq!(
        tui.hosted_canvas().map(|canvas| canvas.clip),
        Some(&[area][..])
    );
    assert!(
        !stage.screen().contains("merge-runner"),
        "the cells are left blank for the canvas"
    );
    snapshot("swarm", &mut stage);

    // Empty canvas at the view's bottom left drags the view.
    let origin = stage
        .shell
        .metrics
        .origin(stage.shell.grid_area(), stage.shell.cols);
    let cell = stage.shell.metrics.cell;
    let bar = tab_bar::height(&stage.shell.metrics);
    let from = Point::new(
        origin.x + (f32::from(area.x) + 0.5) * cell.width,
        origin.y + (f32::from(area.bottom()) - 1.5) * cell.height + bar,
    );
    let before = pan(&stage);
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(Point::new(from.x + 40.0, from.y));
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
    let moved = pan(&stage).0 - before.0;
    assert!((moved + 40.0 / cell.width).abs() < 1e-3, "{moved}");

    // The wheel pans it down.
    stage
        .shell
        .wheel(MouseScrollDelta::LineDelta(0.0, -1.0), stage.now);
    stage.shell.frame(stage.now);
    assert!(pan(&stage).1 > before.1);
}

#[test]
fn a_click_through_the_window_opens_main_at_any_zoom_and_pan() {
    use aura_ui_terminal::swarm::model::ObjectKey;
    use aura_ui_terminal::swarm::open::SwarmItem;
    let mut stage = swarm_stage();
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.zoom_canvas(2.0, Some((0.0, 0.0)));
    tui.pan_canvas(1.25, 0.5);
    stage.shell.frame(stage.now);
    let tui = &stage.shell.tabs.front().tui;
    let canvas = tui.hosted_canvas().expect("drawn");
    let main = tui.swarm().layout().rect_of(&ObjectKey::Main).unwrap();
    let (cx, cy) = (f32::from(main.x) + 3.5, f32::from(main.y) + 1.5);
    let origin = stage
        .shell
        .metrics
        .origin(stage.shell.grid_area(), stage.shell.cols);
    let cell = stage.shell.metrics.cell;
    let bar = tab_bar::height(&stage.shell.metrics);
    let at = Point::new(
        origin.x + (f32::from(canvas.area.x) + (cx - canvas.pan.0) * canvas.zoom) * cell.width,
        origin.y
            + (f32::from(canvas.area.y) + (cy - canvas.pan.1) * canvas.zoom) * cell.height
            + bar,
    );
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(
        tui.swarm_detail().map(|detail| &detail.item),
        Some(&SwarmItem::Main)
    );
}
