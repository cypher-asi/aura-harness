//! The panel bars' look, pinned in pixel goldens (`crate::golden`): the
//! four panels at rest, the accent mid-swipe in each tab style, every
//! icon box and a tab under the pointer, a member's header bar with its
//! info, PLAN and boxes, and a coloured info.

use super::*;
use crate::geom::rgba;
use crate::golden::{check_layers, Page};
use crate::scene::Layers;
use aura_ui_terminal::animation::AccentSpan;
use aura_ui_terminal::{AgentsTab, TabStyle, Theme};

/// The grid starts this far down the window, under the title bar.
const TOP: f32 = 20.0;

/// The bars of `model` with the pointer at `pointer`, against golden
/// `name`.
fn golden(name: &str, model: &Model, pointer: Option<Point>) {
    let mut chrome = Chrome::default();
    chrome.update(model.clone(), pointer);
    let page = Page {
        width: 1200,
        height: 720,
        background: rgba(model.palette.bg),
    };
    crate::text::with(|text| {
        let mut out = Layers::default();
        chrome.quads(text, &mut out, TOP);
        check_layers(name, page, &out, None, text);
    });
}

/// The middle of `rect`.
fn middle(rect: Rectangle) -> Point {
    Point::new(rect.center_x(), rect.center_y())
}

/// [`four_panes`] with every icon box a bar can have.
fn boxes() -> Model {
    let mut model = four_panes();
    model.panes[0].tabs = AgentsTab::LABELLED.map(PaneTab::Agents).to_vec();
    model.panes[0].icon_tab = Some(PaneTab::Agents(AgentsTab::Bench));
    let lead = [AgentsTab::Archive, AgentsTab::Integrations];
    model.panes[0].lead_icon_tabs = lead.map(PaneTab::Agents).to_vec();
    let chat = &mut model.panes[1];
    chat.tabs.clear();
    chat.active = None;
    chat.title = Some("RECORD #60".into());
    chat.closable = true;
    chat.expand = Some(true);
    let side = &mut model.panes[3];
    side.scope = Some(true);
    side.expand = Some(false);
    side.icon_tab = Some(PaneTab::Side(SidePanelTab::Host));
    model
}

#[test]
fn the_bars_at_rest_and_mid_swipe_look_as_ever() {
    golden("chrome-rest", &four_panes(), None);
    for (style, name) in [
        (TabStyle::Full, "full"),
        (TabStyle::Bottom, "bottom"),
        (TabStyle::Borderless, "borderless"),
    ] {
        let mut model = four_panes();
        model.palette = Palette::from_theme(&Theme::by_name("cyber").with_tab_style(style));
        model.panes[1].accent = Some(AccentSpan {
            start: 0.4,
            end: 1.3,
        });
        golden(&format!("chrome-swipe-{name}"), &model, None);
        model.panes[1].accent = Some(AccentSpan::on(1));
        model.panes[1].active = Some(model.panes[1].tabs[1]);
        golden(&format!("chrome-shown-{name}"), &model, None);
    }
}

#[test]
fn every_box_and_a_tab_under_the_pointer_look_as_ever() {
    let model = boxes();
    let mut chrome = Chrome::default();
    chrome.update(model.clone(), None);
    let mut spots = Vec::new();
    for bar in &chrome.layout.bars {
        spots.extend(bar.close.map(|rect| ("close", rect)));
        spots.extend(bar.expand.map(|(rect, _)| ("expand", rect)));
        spots.extend(bar.scope.map(|(rect, _)| ("scope", rect)));
        let icons = bar.tabs.icons().map(|(rect, _)| ("icon", rect));
        spots.extend(icons.take(2));
        let labels = bar.tabs.labels.iter().map(|label| ("tab", label.rect));
        spots.extend(labels.skip(1).take(1));
    }
    golden("chrome-boxes", &model, None);
    for (index, (what, rect)) in spots.into_iter().enumerate() {
        golden(
            &format!("chrome-hover-{index}-{what}"),
            &model,
            Some(middle(rect)),
        );
    }
}

#[test]
fn a_members_header_and_a_coloured_info_look_as_ever() {
    let mut model = four_panes();
    let chat = &mut model.panes[1];
    chat.title = Some("WORKER".into());
    chat.title_style = TitleStyle::AgentHeader;
    chat.info = Some("WK7 \u{b7} subagent".into());
    chat.closable = true;
    chat.expand = Some(false);
    chat.plan = true;
    model.panes[2].info_color = ratatui::style::Color::Rgb(220, 120, 40);
    golden("chrome-header", &model, None);
    let layout = Layout::of(&model);
    let bar = &layout.bars[1];
    let plan = bar.plan.expect("a PLAN box");
    golden("chrome-header-plan-hover", &model, Some(middle(plan)));
    let tab = bar.tabs.labels[1].rect;
    golden("chrome-header-tab-hover", &model, Some(middle(tab)));
    let close = bar.close.expect("a close box");
    golden("chrome-header-close-hover", &model, Some(middle(close)));
}
