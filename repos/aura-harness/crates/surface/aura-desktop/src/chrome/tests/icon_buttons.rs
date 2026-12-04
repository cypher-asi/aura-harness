//! The bars' icon buttons, the close, expand and `*` boxes and the icon
//! tabs: the window title bar's square, with no border, filled only
//! under the pointer with its corners rounded.

use super::*;
use crate::scene::{Fill, Layers, Quad};
use crate::text::TextSystem;
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::AgentsTab;

/// The four panels with every icon button a bar can have: a closable,
/// expandable chat showing a record, a scoped, expandable side panel with
/// HOST's computer, and the agents bar's three icon tabs.
fn every_icon_button() -> Model {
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
    chat.expand = Some(false);
    let side = &mut model.panes[3];
    side.scope = Some(false);
    side.expand = Some(false);
    side.icon_tab = Some(PaneTab::Side(SidePanelTab::Host));
    model
}

/// Every icon button's box, with what the pointer over it hits.
fn icon_boxes(chrome: &Chrome) -> Vec<(Rectangle, Hit)> {
    let mut boxes = Vec::new();
    for bar in &chrome.layout.bars {
        boxes.extend(bar.close.map(|rect| (rect, Hit::Close(bar.pane))));
        boxes.extend(bar.expand.map(|(rect, _)| (rect, Hit::Expand(bar.pane))));
        boxes.extend(bar.scope.map(|(rect, _)| (rect, Hit::Scope(bar.pane))));
        boxes.extend(bar.tabs.icons().map(|(rect, tab)| (rect, Hit::Tab(tab))));
    }
    boxes
}

fn draw(chrome: &Chrome) -> Layers {
    let (mut text, mut out) = (TextSystem::new(), Layers::default());
    chrome.quads(&mut text, &mut out, 0.0);
    out
}

/// The solid quads that reach into `rect`.
fn solids_in(out: &Layers, rect: Rectangle) -> Vec<Quad> {
    let overlaps = |q: &&Quad| {
        let (x, y) = (q.x as f32, q.y as f32);
        x < rect.x + rect.width
            && x + q.w as f32 > rect.x
            && y < rect.y + rect.height
            && y + q.h as f32 > rect.y
    };
    out.under
        .iter()
        .filter(|q| q.fill == Fill::Solid)
        .filter(overlaps)
        .copied()
        .collect()
}

#[test]
fn every_icon_box_is_there_to_test() {
    let mut chrome = Chrome::default();
    chrome.update(every_icon_button(), None);
    let hits: Vec<Hit> = icon_boxes(&chrome)
        .into_iter()
        .map(|(_, hit)| hit)
        .collect();
    assert!(hits.contains(&Hit::Close(Pane::Chat)), "{hits:?}");
    assert!(hits.contains(&Hit::Expand(Pane::Chat)), "{hits:?}");
    assert!(hits.contains(&Hit::Scope(Pane::Side)), "{hits:?}");
    assert!(hits.contains(&Hit::Expand(Pane::Side)), "{hits:?}");
    let tabs = hits.iter().filter(|hit| matches!(hit, Hit::Tab(_))).count();
    assert_eq!(tabs, 4, "three agents icons and HOST's: {hits:?}");
}

#[test]
fn every_icon_box_is_the_title_bars_square() {
    let model = every_icon_button();
    let side = crate::tab_bar::box_height(&model.metrics);
    assert!((side - 28.0).abs() < f32::EPSILON, "{side}");
    let mut chrome = Chrome::default();
    chrome.update(model, None);
    for (rect, hit) in icon_boxes(&chrome) {
        assert!(
            (rect.height - side).abs() < f32::EPSILON,
            "{hit:?} {rect:?}"
        );
        assert!((rect.width - side).abs() < f32::EPSILON, "{hit:?} {rect:?}");
    }
}

#[test]
fn no_icon_box_has_a_border() {
    let mut chrome = Chrome::default();
    chrome.update(every_icon_button(), None);
    let out = draw(&chrome);
    for (rect, hit) in icon_boxes(&chrome) {
        assert_eq!(solids_in(&out, rect), Vec::new(), "{hit:?} {rect:?}");
    }
}

#[test]
fn an_icon_box_under_the_pointer_is_one_square_hover_fill() {
    let model = every_icon_button();
    let hover = crate::geom::rgba(model.palette.hover);
    let mut chrome = Chrome::default();
    chrome.update(model, None);
    for (rect, hit) in icon_boxes(&chrome) {
        chrome.point(Some(Point::new(rect.center_x(), rect.center_y())));
        assert_eq!(chrome.hover(), Some(hit));
        let out = draw(&chrome);
        let [fill] = solids_in(&out, rect)[..] else {
            panic!("{hit:?}: one fill, no edge: {:?}", solids_in(&out, rect));
        };
        assert_eq!(fill.color, hover, "{hit:?}");
        assert_eq!(fill.radius, ICON_BUTTON_RADIUS, "{hit:?}: rounded");
        let drawn = (fill.x as f32, fill.y as f32, fill.w as f32, fill.h as f32);
        let want = (rect.x.round(), rect.y.round(), rect.width, rect.height);
        assert_eq!(drawn, want, "{hit:?}");
    }
}

#[test]
fn a_shown_icon_tab_is_in_the_accent_with_no_border() {
    let mut model = every_icon_button();
    let host = PaneTab::Side(SidePanelTab::Host);
    model.panes[3].active = Some(host);
    let accent = crate::geom::rgba(model.palette.accent);
    let mut chrome = Chrome::default();
    chrome.update(model, None);
    let rect = chrome.layout.bars[3].tabs.icon.expect("HOST's box").0;
    let out = draw(&chrome);
    assert_eq!(solids_in(&out, rect), Vec::new());
    let inside =
        |q: &&Quad| q.fill == Fill::Mask && rect.contains(Point::new(q.x as f32, q.y as f32));
    let icon = out.under.iter().find(inside).expect("the icon");
    assert_eq!(icon.color, accent);
}

/// Whether `a` and `b` share any pixel.
fn overlap(a: Rectangle, b: Rectangle) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

#[test]
fn every_box_keeps_inside_its_bar_and_off_its_neighbours() {
    let mut chrome = Chrome::default();
    chrome.update(every_icon_button(), None);
    for bar in &chrome.layout.bars {
        let mut boxes: Vec<Rectangle> = bar.close.into_iter().chain(bar.plan).collect();
        boxes.extend(bar.expand.map(|(rect, _)| rect));
        boxes.extend(bar.scope.map(|(rect, _)| rect));
        boxes.extend(bar.tabs.icons().map(|(rect, _)| rect));
        boxes.extend(bar.tabs.labels.iter().map(|tab| tab.rect));
        boxes.extend(bar.title.as_ref().map(|title| title.rect));
        let frame = bar.rect;
        for rect in &boxes {
            // A pixel clear of the frame's line above and the rule below.
            assert!(
                rect.y > frame.y + 1.0,
                "{:?}: {rect:?} in {frame:?}",
                bar.pane
            );
            let (bottom, end) = (rect.y + rect.height, frame.y + frame.height);
            assert!(bottom < end - 1.0, "{:?}: {rect:?} in {frame:?}", bar.pane);
            assert!(rect.x >= frame.x && rect.x + rect.width <= frame.x + frame.width);
        }
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!(!overlap(*a, *b), "{:?}: {a:?} and {b:?}", bar.pane);
            }
        }
    }
}
