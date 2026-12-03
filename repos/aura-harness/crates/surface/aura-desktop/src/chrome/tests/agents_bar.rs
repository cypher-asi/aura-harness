//! The agents panel's bar: its labelled tabs, then ARCHIVE's box,
//! INTEGRATIONS' plug and BENCH's wrench as square icon boxes at its
//! right end, each with Carbon's icon centred in it.

use super::*;
use aura_ui_terminal::AgentsTab;

/// The four panels, the agents bar listing its labelled tabs and ending
/// in BENCH's wrench.
fn agents_with_bench() -> (Model, PaneTab) {
    let bench = PaneTab::Agents(AgentsTab::Bench);
    let mut model = four_panes();
    model.panes[0].tabs = AgentsTab::LABELLED.map(PaneTab::Agents).to_vec();
    model.panes[0].icon_tab = Some(bench);
    (model, bench)
}

/// [`agents_with_bench`] with ARCHIVE's box and INTEGRATIONS' plug left
/// of the wrench, as the terminal UI hands the bar over.
fn agents_with_icon_tabs() -> Model {
    let (mut model, _) = agents_with_bench();
    let lead = [AgentsTab::Archive, AgentsTab::Integrations];
    model.panes[0].lead_icon_tabs = lead.map(PaneTab::Agents).to_vec();
    model
}

#[test]
fn benchs_wrench_is_a_square_tab_box_at_the_agents_bars_right_end() {
    let (model, bench) = agents_with_bench();
    let layout = Layout::of(&model);
    let bar = &layout.bars[0];
    let (icon, tab) = bar.tabs.icon.expect("room for the icon box");
    assert_eq!(tab, bench);
    assert!(
        (icon.width - icon.height).abs() < f32::EPSILON,
        "square: {icon:?}"
    );
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert_eq!(last.tab, PaneTab::Agents(AgentsTab::Workflows));
    assert!(last.rect.x + last.rect.width < icon.x);
    assert!(icon.x + icon.width <= bar.rect.x + bar.rect.width);
    assert!(
        bar.tabs.labels.iter().all(|label| label.tab != bench),
        "it has no label's box"
    );
    let middle = Point::new(icon.center_x(), icon.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Tab(bench)));
}

#[test]
fn the_integrations_plug_is_a_box_just_left_of_benchs_wrench() {
    let (mut model, bench) = agents_with_bench();
    let integrations = PaneTab::Agents(AgentsTab::Integrations);
    model.panes[0].lead_icon_tabs = vec![integrations];
    let layout = Layout::of(&model);
    let bar = &layout.bars[0];
    let (wrench, _) = bar.tabs.icon.expect("room for the wrench");
    let &(plug, tab) = bar.tabs.lead_icons.first().expect("room for the plug");
    assert_eq!(tab, integrations);
    assert!((plug.width - wrench.width).abs() < f32::EPSILON, "same box");
    assert!(plug.x + plug.width < wrench.x, "left of the wrench");
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < plug.x);
    let middle = Point::new(plug.center_x(), plug.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Tab(integrations)));
    let middle = Point::new(wrench.center_x(), wrench.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Tab(bench)));
}

#[test]
fn the_archive_box_is_the_first_of_three_icon_boxes() {
    let model = agents_with_icon_tabs();
    let layout = Layout::of(&model);
    let bar = &layout.bars[0];
    let icons: Vec<(Rectangle, PaneTab)> = bar.tabs.icons().collect();
    let tabs: Vec<PaneTab> = icons.iter().map(|&(_, tab)| tab).collect();
    let expected = AgentsTab::ICON_TABS.map(PaneTab::Agents);
    assert_eq!(tabs, expected, "left to right");
    for pair in icons.windows(2) {
        assert!(pair[0].0.x + pair[0].0.width < pair[1].0.x, "{pair:?}");
        assert!(
            (pair[0].0.width - pair[1].0.width).abs() < f32::EPSILON,
            "same box"
        );
    }
    let (boxed, archive) = icons[0];
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < boxed.x, "after the labels");
    let middle = Point::new(boxed.center_x(), boxed.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Tab(archive)));
}

#[test]
fn the_icon_tabs_hold_carbon_icons_in_their_middles() {
    let (chrome, out) = bar_quads(agents_with_icon_tabs());
    let icons: Vec<Rectangle> = chrome.layout.bars[0].tabs.icons().map(|(r, _)| r).collect();
    assert_eq!(icons.len(), AgentsTab::ICON_TABS.len());
    for rect in icons {
        assert_icon_centred(&out, rect);
    }
}
