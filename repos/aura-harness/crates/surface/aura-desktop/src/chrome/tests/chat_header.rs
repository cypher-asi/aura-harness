//! The chat's bar over an agent: the PLAN box at its right end, and a
//! channel member's name centred on the accent, the tabs before it
//! staying put whatever the name.

use super::*;
use crate::chrome::quads::{accent_palette, title_box_quads};
use crate::geom::{rgba, Color, Size};
use crate::scene::{Fill, Layers, Quad};
use crate::text::TextSystem;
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
fn a_members_header_title_has_no_box_of_its_own_and_is_in_the_ink() {
    let model = member_bar("WORKER", true);
    let palette = model.palette;
    let rect = Rectangle::new(Point::new(10.0, 10.0), Size::new(80.0, 18.0));
    let mut out = Vec::new();
    let ink = title_box_quads(&mut out, rect, TitleStyle::AgentHeader, (&palette, 1.0));
    assert_eq!(ink, rgba(palette.on_accent));
    assert_eq!(out, Vec::new(), "the bar's fill is its box");

    let mut boxed = Vec::new();
    let ink = title_box_quads(&mut boxed, rect, TitleStyle::Boxed, (&palette, 1.0));
    assert_eq!(ink, rgba(palette.text));
    assert!(boxed.iter().all(|quad| quad.color == rgba(palette.faint)));
}

/// `model`'s bars drawn, the pointer at `pointer`, and the chat's bar.
fn drawn(model: Model, pointer: Option<Point>) -> (Layers, Chrome) {
    let mut chrome = Chrome::default();
    chrome.update(model, pointer);
    let (mut text, mut out) = (TextSystem::new(), Layers::default());
    chrome.quads(&mut text, &mut out, 0.0);
    (out, chrome)
}

/// Whether quad `q` starts inside `rect`.
fn starts_in(q: &Quad, rect: Rectangle) -> bool {
    rect.contains(Point::new(q.x as f32, q.y as f32))
}

#[test]
fn a_members_whole_bar_is_one_accent_fill_over_its_frame() {
    let model = member_bar("WORKER", true);
    let (accent, cell) = (rgba(model.palette.accent), model.metrics.cell);
    let (out, chrome) = drawn(model, None);
    let rect = chrome.layout.bars[1].rect;
    let fill = out
        .under
        .iter()
        .find(|q| q.fill == Fill::Solid && q.color == accent && q.w as f32 >= rect.width)
        .expect("the bar's accent fill");
    let (x, y, w, h) = (fill.x as f32, fill.y as f32, fill.w as f32, fill.h as f32);
    assert!(
        x <= rect.x && y <= rect.y,
        "over the frame's strokes: {fill:?}"
    );
    assert!(x + w > rect.x + rect.width, "and its right one: {fill:?}");
    let bottom = rect.y + rect.height;
    assert!(
        y + h <= bottom && y + h > bottom - 2.0,
        "up to the rule: {fill:?}"
    );

    // The grid's border stroke on the bar's left edge starts where the
    // fill does: the bar's first column is the chat panel's, 30.
    let column = Rectangle::new(Point::new((6.0 + 30.0 * cell.width).round(), 0.0), cell);
    let mut text = TextSystem::new();
    let mut stroke = Vec::new();
    assert!(crate::shapes::draw(
        &mut stroke,
        text.atlas_mut(),
        '│',
        column,
        [255; 4]
    ));
    assert_eq!(stroke.iter().map(|q| q.x).min(), Some(fill.x), "{stroke:?}");

    let (plain, chrome) = drawn(four_panes(), None);
    let rect = chrome.layout.bars[1].rect;
    let wide = |q: &&Quad| q.color == accent && q.w as f32 >= rect.width / 2.0;
    assert_eq!(plain.under.iter().find(wide), None, "a plain bar has none");
}

#[test]
fn everything_on_a_members_bar_is_in_the_ink() {
    let model = member_bar("WORKER", true);
    let base = model.palette;
    let on = accent_palette(&base);
    let (ink, rest) = (rgba(base.on_accent), rgba(on.muted));
    let (out, chrome) = drawn(model, None);
    let bar = chrome.layout.bars[1].rect;
    let glyphs: Vec<&Quad> = (out.over.iter())
        .chain(out.under.iter().filter(|q| q.fill != Fill::Solid))
        .filter(|q| starts_in(q, bar))
        .collect();
    assert!(
        glyphs.len() > 20,
        "name, info, tabs and icons: {}",
        glyphs.len()
    );
    assert!(
        glyphs.iter().any(|q| q.color == ink),
        "the name and the shown tab"
    );
    for q in glyphs {
        assert!(q.color == ink || q.color == rest, "{q:?}");
    }
    let lines = [rgba(base.accent), ink, rest, rgba(on.faint)];
    for q in out.under.iter().filter(|q| q.fill == Fill::Solid) {
        if starts_in(q, bar) {
            assert!(lines.contains(&q.color), "{q:?}");
        }
    }
}

#[test]
fn a_box_under_the_pointer_on_the_header_is_shaded_and_its_icon_stays_dark() {
    let model = member_bar("WORKER", true);
    let base = model.palette;
    let on = accent_palette(&base);
    let close = Layout::of(&model).bars[1].close.expect("the close box");
    let middle = Point::new(close.center_x(), close.center_y());
    let (out, chrome) = drawn(model, Some(middle));
    assert_eq!(chrome.hover(), Some(Hit::Close(Pane::Chat)));
    let inside: Vec<&Quad> = (out.under.iter())
        .chain(&out.over)
        .filter(|q| starts_in(q, close))
        .collect();
    let shade = inside
        .iter()
        .find(|q| q.fill == Fill::Solid && q.color == rgba(on.hover))
        .expect("the hover fill");
    assert_eq!(
        (shade.w as f32, shade.h as f32),
        (close.width, close.height)
    );
    assert_ne!(on.hover, base.hover);
    assert_ne!(on.hover, base.accent);
    let cross: Vec<_> = inside
        .iter()
        .filter(|q| q.color != rgba(on.hover))
        .collect();
    assert!(!cross.is_empty(), "the cross is drawn");
    assert!(
        cross.iter().all(|q| q.color == rgba(base.on_accent)),
        "{cross:?}"
    );
}

/// The WCAG contrast ratio of two opaque colors.
fn contrast(a: Color, b: Color) -> f32 {
    let linear = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = |c: Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn the_ink_reads_on_the_accent_and_its_hover_in_every_theme() {
    for name in ["cyber", "day", "matrix", "synthwave", "minimal"] {
        let theme = aura_ui_terminal::Theme::by_name(name);
        let base = Palette::from_theme(&theme);
        let want = if theme.fills_background() {
            base.fg
        } else {
            base.bg
        };
        assert_eq!(base.on_accent, want, "{name}: a theme token");
        let on = accent_palette(&base);
        let resting = contrast(base.on_accent, base.accent);
        let hovered = contrast(base.on_accent, on.hover);
        assert!(resting >= 4.0, "{name}: {resting} on the accent");
        assert!(hovered >= 4.5, "{name}: {hovered} under the pointer");
    }
}
