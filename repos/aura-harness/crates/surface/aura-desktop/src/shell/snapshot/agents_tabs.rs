//! The agents panel in the window: its bar keeps CHANNELS, PROJECTS,
//! AGENTS and WORKFLOWS as labelled tabs followed by ARCHIVE's,
//! INTEGRATIONS' and BENCH's icon boxes, and under it each tab paints
//! its own list alone, with no other tab's heading.

use super::fixtures::seed;
use crate::shell::tests::{stage, Stage};
use aura_ui::icon::Icon;
use aura_ui_terminal::{AgentsTab, PaneTab};

/// What each tab's own list paints in the seeded window: its search
/// row's placeholder.
fn own_content(tab: AgentsTab) -> &'static str {
    match tab {
        AgentsTab::Channels => "Search channels",
        AgentsTab::Projects => "Search projects",
        AgentsTab::Roster => "Search agents",
        AgentsTab::Bench => "Search benchmarks",
        AgentsTab::Archive => "Search archive",
        AgentsTab::Integrations => "Search integrations",
        AgentsTab::Workflows => "Search workflows",
    }
}

fn show(h: &mut Stage, tab: AgentsTab) -> String {
    let tui = &mut h.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(tab));
    tui.settle_tab_swipes();
    h.screen()
}

/// The ways a list heading for `label` reads in the window: with the
/// terminal's chevrons or Carbon's.
fn headings(label: &str) -> Vec<String> {
    let chevrons = [
        "▸".to_owned(),
        "▾".to_owned(),
        Icon::FoldOpen.hosted().trim_end().to_owned(),
        Icon::FoldClosed.hosted().trim_end().to_owned(),
    ];
    chevrons
        .into_iter()
        .map(|chevron| format!("{chevron}  {label}"))
        .collect()
}

#[test]
fn every_agents_tab_paints_its_own_list_and_no_other_tabs_heading() {
    let mut h = stage();
    seed(&mut h);
    for tab in AgentsTab::ALL {
        let screen = show(&mut h, tab);
        assert!(screen.contains(own_content(tab)), "{tab:?}:\n{screen}");
        for other in AgentsTab::ALL {
            for heading in headings(other.label()) {
                assert!(
                    !screen.contains(&heading),
                    "{tab:?} paints {heading:?}:\n{screen}"
                );
            }
        }
    }
}

#[test]
fn the_agents_bar_is_four_labelled_tabs_then_three_icons_on_every_tab() {
    let mut h = stage();
    seed(&mut h);
    let order = AgentsTab::LABELLED.into_iter().chain(AgentsTab::ICON_TABS);
    for tab in AgentsTab::ALL {
        show(&mut h, tab);
        let spots: Vec<f32> = order
            .clone()
            .map(|shown| {
                let spot = h.shell.chrome.spot(PaneTab::Agents(shown));
                spot.unwrap_or_else(|| panic!("{tab:?}: no {shown:?} on the bar"))
                    .x
            })
            .collect();
        assert!(
            spots.windows(2).all(|pair| pair[0] < pair[1]),
            "{tab:?}: left to right {spots:?}"
        );
    }
}
