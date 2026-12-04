//! The side panel's bar: FILES, REPO, TRACE and TASKS in full, then
//! PROCESSES' pulse and HOST's computer as icon tabs, then the `*` and
//! `⤢` buttons, every box as tall as the icon buttons.

use super::*;

/// The four panels, the side bar `width` columns wide with the tabs,
/// icons and buttons the terminal UI hands over outside a channel.
fn side_bar(width: u16) -> Model {
    let mut model = four_panes();
    let side = &mut model.panes[3];
    side.area = Rect::new(100, 20, width, 20);
    side.bar = Rect::new(100, 20, width, 2);
    side.tabs = [
        SidePanelTab::Files,
        SidePanelTab::Repo,
        SidePanelTab::Trace,
        SidePanelTab::Tasks,
    ]
    .map(PaneTab::Side)
    .to_vec();
    side.active = side.tabs.first().copied();
    side.lead_icon_tabs = vec![PaneTab::Side(SidePanelTab::Processes)];
    side.icon_tab = Some(PaneTab::Side(SidePanelTab::Host));
    side.scope = Some(false);
    side.expand = Some(false);
    model
}

#[test]
fn the_side_bar_shows_its_labels_in_full_then_the_two_icon_tabs() {
    let layout = Layout::of(&side_bar(42));
    let bar = &layout.bars[3];
    let labels: Vec<&str> = bar.tabs.labels.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(labels, ["FILES", "REPO", "TRACE", "TASKS"]);
    let icons: Vec<PaneTab> = bar.tabs.icons().map(|(_, tab)| tab).collect();
    assert_eq!(
        icons,
        [
            PaneTab::Side(SidePanelTab::Processes),
            PaneTab::Side(SidePanelTab::Host)
        ]
    );
    let (pulse, _) = bar.tabs.lead_icons[0];
    let at = Point::new(pulse.center_x(), pulse.center_y());
    assert_eq!(
        layout.hit(at),
        Some(Hit::Tab(PaneTab::Side(SidePanelTab::Processes)))
    );
    assert!(bar.scope.is_some() && bar.expand.is_some(), "both buttons");
}

#[test]
fn every_tab_box_is_as_tall_as_the_icon_buttons() {
    let model = side_bar(42);
    let side = crate::tab_bar::box_height(&model.metrics);
    let layout = Layout::of(&model);
    let bar = &layout.bars[3];
    let icons: Vec<Rectangle> = bar
        .tabs
        .icons()
        .map(|(rect, _)| rect)
        .chain(bar.scope.map(|(rect, _)| rect))
        .chain(bar.expand.map(|(rect, _)| rect))
        .collect();
    assert_eq!(icons.len(), 4, "PROCESSES, HOST, * and ⤢");
    let top = icons[0].y;
    for rect in bar
        .tabs
        .labels
        .iter()
        .map(|label| label.rect)
        .chain(icons.iter().copied())
    {
        assert!((rect.height - side).abs() < f32::EPSILON, "{rect:?}");
        assert!((rect.y - top).abs() < f32::EPSILON, "one row: {rect:?}");
    }
}
