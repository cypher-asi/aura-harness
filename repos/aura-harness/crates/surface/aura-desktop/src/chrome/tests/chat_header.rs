//! The chat's bar over an agent: the PLAN box at its right end, and a
//! channel member's name centred on the accent, the tabs before it
//! staying put whatever the name.

use super::*;
use crate::chrome::quads::{header_ink, title_box_quads};
use crate::geom::{rgba, Size};
use aura_ui_terminal::TitleStyle;

/// [`four_panes`] with the chat's bar over a channel member named
/// `name`, ending in an expand box, a close box and, with `plan`, a PLAN
/// box.
fn member_bar(name: &str, plan: bool) -> Model {
    let mut model = four_panes();
    let chat = &mut model.panes[1];
    chat.title = Some(name.into());
    chat.title_style = TitleStyle::AgentHeader;
    chat.info = Some("WK7 · subagent".into());
    chat.closable = true;
    chat.expand = Some(false);
    chat.plan = plan;
    model
}

#[test]
fn the_plan_box_sits_left_of_the_expand_box_at_the_right_end() {
    let layout = Layout::of(&member_bar("WORKER", true));
    let bar = &layout.bars[1];
    let plan = bar.plan.expect("room for the PLAN box");
    let (expand, _) = bar.expand.expect("room for the expand box");
    assert!(plan.x + plan.width < expand.x, "{plan:?} {expand:?}");
    assert!(plan.x > bar.rect.center_x(), "at the right end");
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < plan.x);
    let middle = Point::new(plan.center_x(), plan.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Plan(Pane::Chat)));

    let without = Layout::of(&member_bar("WORKER", false));
    assert_eq!(without.bars[1].plan, None, "no plan, no box");
}

#[test]
fn the_plan_box_shows_on_an_agents_own_tab_bar_too() {
    let mut model = four_panes();
    model.panes[1].plan = true;
    let layout = Layout::of(&model);
    let bar = &layout.bars[1];
    let plan = bar.plan.expect("room for the PLAN box");
    assert!(plan.x + plan.width <= bar.rect.x + bar.rect.width);
    assert!(bar.title.is_none());
}

#[test]
fn a_members_name_is_centred_and_the_tabs_stay_put_whatever_it_is() {
    let tabs_of = |name: &str| {
        let layout = Layout::of(&member_bar(name, true));
        let bar = &layout.bars[1];
        let header = bar.title.clone().expect("room for the name");
        assert_eq!(header.style, TitleStyle::AgentHeader);
        assert!(
            (header.rect.center_x() - bar.rect.center_x()).abs() <= 1.0,
            "{name}: centred, {:?} in {:?}",
            header.rect,
            bar.rect
        );
        let rects: Vec<Rectangle> = bar.tabs.labels.iter().map(|label| label.rect).collect();
        assert_eq!(rects.len(), 2, "CHAT and TERMINAL");
        assert!(rects[0].x < bar.rect.x + 12.0, "packed from the left");
        assert!(rects[1].x + rects[1].width < header.rect.x);
        rects
    };
    assert_eq!(tabs_of("WORKER"), tabs_of("A MUCH LONGER WORKER NAME"));
}

#[test]
fn a_name_without_room_is_left_out_and_the_tabs_stay() {
    let long = "N".repeat(80);
    let layout = Layout::of(&member_bar(&long, true));
    let bar = &layout.bars[1];
    assert!(bar.title.is_none(), "{:?}", bar.title);
    assert_eq!(bar.tabs.labels.len(), 2, "CHAT and TERMINAL stay");
}

#[test]
fn a_members_header_is_the_accent_with_dark_text_and_no_edge() {
    let model = member_bar("WORKER", true);
    let palette = model.palette;
    let rect = Rectangle::new(Point::new(10.0, 10.0), Size::new(80.0, 18.0));
    let mut out = Vec::new();
    let ink = title_box_quads(&mut out, rect, TitleStyle::AgentHeader, (&palette, 1.0));
    assert_eq!(ink, header_ink());
    assert_eq!(out.len(), 1, "one fill: {out:?}");
    assert_eq!(out[0].color, rgba(palette.accent));
    assert!(out.iter().all(|quad| quad.color != rgba(palette.faint)));

    let mut boxed = Vec::new();
    let ink = title_box_quads(&mut boxed, rect, TitleStyle::Boxed, (&palette, 1.0));
    assert_eq!(ink, palette.text);
    assert!(boxed.iter().all(|quad| quad.color == rgba(palette.faint)));
}
