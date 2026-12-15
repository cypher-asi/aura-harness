//! The copy buttons on INFO's headings in the window: the side panel is
//! painted by the window, not the grid, and a click on a heading's copy
//! icon still puts its text on the clipboard, shows the check for a
//! moment and leaves the heading as it was. A click elsewhere on the
//! heading still folds it.

use super::support::{click_at, click_glyph, click_on};
use super::*;
use aura_ui::events::{ChannelProjectView, ChannelSummary};
use aura_ui::icon::Icon;
use aura_ui_terminal::{AgentsTab, SidePanelTab};

/// `#zode`, working in `/src/zodeproj`, open on its INFO tab.
fn info_stage() -> Stage {
    let mut stage = stage();
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        project: Some(ChannelProjectView {
            id: "p1".into(),
            name: "zodeproj".into(),
            folder: "/src/zodeproj".into(),
            github: None,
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
    stage.draw();
    let _ = stage.shell.take_effects();
    stage
}

/// Whether grid row `row`, as the window shows it, holds `icon`.
fn shows(stage: &Stage, row: u16, icon: Icon) -> bool {
    let glyph = icon.hosted();
    stage
        .shell
        .shown_row(row)
        .iter()
        .any(|cell| cell.symbol() == glyph)
}

/// The INFO heading reading `label`: the row showing it and a copy
/// icon, and the column its label starts in.
fn info_heading(stage: &Stage, label: &str) -> Position {
    (0..stage.shell.rows)
        .find_map(|row| {
            let cells = stage.shell.shown_row(row);
            let symbols: Vec<&str> = cells.iter().map(|cell| cell.symbol()).collect();
            if !symbols.contains(&Icon::Copy.hosted()) {
                return None;
            }
            let text: String = symbols.concat();
            let byte = text.find(label)?;
            let mut used = 0;
            let col = symbols.iter().position(|symbol| {
                let at = used;
                used += symbol.len();
                at >= byte
            })?;
            Some(Position::new(u16::try_from(col).ok()?, row))
        })
        .unwrap_or_else(|| panic!("{label} heading with a copy button"))
}

#[test]
fn info_copy_button_copies_shows_a_check_and_leaves_the_heading() {
    let mut stage = info_stage();
    let heading = info_heading(&stage, "CHANNEL").y;
    assert!(
        shows(&stage, heading, Icon::FoldOpen),
        "CHANNEL starts open"
    );
    click_glyph(&mut stage, heading, Icon::Copy.hosted());
    stage.draw();
    assert_eq!(
        stage.shell.take_effects(),
        [Effect::Copy("#zode".into())],
        "the click put the channel's name on the clipboard"
    );
    assert!(!stage.shell.pointer.turning.active(), "nothing folds");
    assert!(shows(&stage, heading, Icon::FoldOpen), "still open");
    assert!(
        shows(&stage, heading, Icon::Checkmark),
        "the check, at once"
    );

    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.age_copied(aura_ui::design::COPIED_FLASH);
    tui.tick();
    stage.draw();
    assert!(shows(&stage, heading, Icon::Copy), "reverted");
    assert!(!shows(&stage, heading, Icon::Checkmark));
}

#[test]
fn info_project_copy_button_copies_the_folder() {
    let mut stage = info_stage();
    let heading = info_heading(&stage, "PROJECT").y;
    click_glyph(&mut stage, heading, Icon::Copy.hosted());
    stage.draw();
    assert_eq!(
        stage.shell.take_effects(),
        [Effect::Copy("/src/zodeproj".into())]
    );
    assert!(shows(&stage, heading, Icon::FoldOpen), "still open");
}

#[test]
fn a_click_on_an_info_headings_label_still_folds_it() {
    let mut stage = info_stage();
    let label = info_heading(&stage, "CHANNEL");
    click_at(&mut stage, label);
    assert!(stage.shell.take_effects().is_empty(), "nothing copied");
    assert!(stage.shell.pointer.turning.active(), "the section folds");
    stage.now += aura_ui::design::FOLD;
    stage.draw();
    assert!(shows(&stage, label.y, Icon::FoldClosed), "folded");
}
