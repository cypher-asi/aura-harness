//! INFO's link to the project's repo on GitHub in the window: the side
//! panel is painted by the window, not the grid, and the arrow at the end
//! of the repo's row (the hosted `Icon::Launch`) still shows a hand and
//! opens the repo in the browser, as a click on the link does.

use super::support::{cell_of, cell_point, click_at, click_on};
use super::*;
use aura_ui::events::{ChannelProjectView, ChannelSummary};
use aura_ui::icon::Icon;
use aura_ui_terminal::{AgentsTab, SidePanelTab};

const SLUG: &str = "zode-org/zodeproj";
const PAGE: &str = "https://github.com/zode-org/zodeproj";

/// `#zode`, its project on GitHub, open on its INFO tab, links held.
fn info_stage() -> Stage {
    let mut stage = stage();
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        project: Some(ChannelProjectView {
            id: "p1".into(),
            name: "zodeproj".into(),
            folder: "/src/zodeproj".into(),
            github: Some(SLUG.into()),
        }),
        ..ChannelSummary::default()
    };
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    click_on(&mut stage, "zode");
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelInfo));
    tui.hold_opened_links();
    stage.draw();
    let _ = stage.shell.take_effects();
    stage
}

fn opened(stage: &Stage) -> Vec<String> {
    stage.shell.tabs.front().tui.opened_links().to_vec()
}

/// The arrow on the repo's row: the hosted launch icon's cell.
fn arrow(stage: &Stage) -> Position {
    let row = cell_of(stage, SLUG).expect("the repo is shown").y;
    let glyph = Icon::Launch.hosted();
    let col = (stage.shell.shown_row(row).iter())
        .position(|cell| cell.symbol() == glyph)
        .expect("an arrow on the repo's row");
    Position::new(u16::try_from(col).unwrap(), row)
}

#[test]
fn the_repo_arrow_shows_a_hand_and_opens_the_repo() {
    let mut stage = info_stage();
    let at = arrow(&stage);
    stage.shell.pointer_moved(cell_point(&stage, at.x, at.y));
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    click_at(&mut stage, at);
    assert_eq!(opened(&stage), [PAGE]);
}

#[test]
fn a_click_on_the_repo_link_opens_it_too() {
    let mut stage = info_stage();
    let link = cell_of(&stage, SLUG).expect("the repo is shown");
    click_at(&mut stage, link);
    assert_eq!(opened(&stage), [PAGE]);
    assert!(stage.shell.take_effects().is_empty(), "nothing copied");
}
