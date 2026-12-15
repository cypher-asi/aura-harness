//! The power box's menu over an open channel: the side panel's title
//! bar, which the menu overlaps, keeps MEMBERS, QUEUE, TASKS and the
//! rest in place while the menu is open, and the menu's entries still
//! take clicks where they are painted.

use super::fold_motion::{channel, channel_stage};
use super::support::{cell_of, click_on};
use super::*;
use aura_ui_terminal::SidePanelTab;

/// The labels the side panel's title bar shows, as last drawn.
fn side_labels(stage: &Stage) -> Vec<String> {
    stage.shell.chrome.bar_tabs(Pane::Side).0
}

#[test]
fn the_power_menu_leaves_a_channels_side_tabs_in_place() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(0));
    let before = side_labels(&stage);
    assert_eq!(
        before.get(..3),
        Some(&["MEMBERS", "QUEUE", "TASKS"].map(String::from)[..]),
        "{before:?}"
    );

    stage.click(Hit::Power, MouseButton::Left);
    assert_eq!(side_labels(&stage), before, "the bar keeps its tabs");
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.modal().is_some(), "the menu is open");
    let side = tui.pane_chrome().iter().find(|c| c.pane == Pane::Side);
    let bar = side.expect("the side panel is drawn").bar;
    assert!(
        tui.overlay().areas().any(|menu| menu.intersects(bar)),
        "the menu, a popup, overlaps the side panel's bar"
    );

    click_on(&mut stage, "Force quit");
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.overlay().is_empty(), "the pick closed the menu");
    assert!(
        cell_of(&stage, "FORCE QUIT").is_some(),
        "its question shows"
    );
}
