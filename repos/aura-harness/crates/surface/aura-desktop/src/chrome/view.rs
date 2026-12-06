//! The panel bars' node trees: every title, tab, box and stroke placed
//! where the layout put it, in the window, the grid `pen.top` down.

use super::quads::Pen;
use super::tabs::{Labelled, TabStrip};
use super::{BarLayout, Boxed, Hit, Info, PLAN};
use crate::geom::Rectangle;
use crate::zui_paint::{glyphs, icon_at};
use aura_ui::zui_look::icon_key;
use aura_ui_terminal::{BarEnd, Icon, PaneTab, SideScope, TabStyle, TitleStyle};
use zui::{Color, Node, Rect, State};

fn rect(at: Rectangle) -> Rect {
    Rect::new(at.x, at.y, at.width, at.height)
}

/// `at` moved down to where the grid starts in the window.
fn lowered(mut at: Rectangle, pen: &Pen) -> Rectangle {
    at.y += pen.top;
    at
}

/// The tab style's variant.
const fn style_variant(style: TabStyle) -> &'static str {
    match style {
        TabStyle::Full => "full",
        TabStyle::Bottom => "bottom",
        TabStyle::Borderless => "borderless",
    }
}

/// A window colour as a node's data colour.
fn data_color(color: crate::geom::Color) -> Color {
    let [r, g, b, a] = crate::geom::rgba(color);
    Color::rgba(r, g, b, a)
}

/// The accent fill behind an agent's header bar, out to the outer edges
/// of the frame's top and side strokes and down to the body's top rule
/// (`stroke_edge`), so it meets them to the pixel.
pub fn header_fill(bar: &BarLayout, pen: &Pen) -> Node {
    let (cell, t) = (pen.cell, pen.border);
    let at = bar.rect;
    let left = stroke_edge(at.x, cell.width, t);
    let right = stroke_edge(at.x + at.width, cell.width, t) + t;
    let top = stroke_edge(at.y + pen.top, cell.height, t);
    let bottom = stroke_edge(at.y + at.height + pen.top, cell.height, t);
    let fill = Rect::new(left, top, right - left, bottom - top);
    Node::stack().child(Node::stack().class("panel-header-fill").place(fill))
}

/// The first pixel of a stroke `t` wide drawn across the middle of the
/// cell `size` long whose middle is at `middle`: the cell starts on a
/// whole pixel, the stroke on the whole pixel nearest its middle.
fn stroke_edge(middle: f32, size: f32, t: f32) -> f32 {
    let start = (middle - size / 2.0).round();
    (start + size / 2.0 - t / 2.0).round()
}

/// Everything on `bar` but its header's fill, the pointer over `hover`.
pub fn bar(bar: &BarLayout, pen: &Pen, hover: Option<Hit>) -> Node {
    let mut out = Node::stack().class("panel-bar");
    if let Some(title) = &bar.title {
        out = out.children(title_nodes(title, pen));
    }
    let tab = match hover {
        Some(Hit::Tab(tab)) => Some(tab),
        _ => None,
    };
    for label in &bar.tabs.labels {
        out = out.children(tab_nodes(&bar.tabs, label, tab, pen));
    }
    for (at, icon_tab) in bar.tabs.icons() {
        let lit = (bar.tabs.active == Some(icon_tab), tab == Some(icon_tab));
        let icon = tab_icon(icon_tab);
        out = out.children(icon_box(lowered(at, pen), lit, icon_glyph(icon), pen));
    }
    let info = bar.info.iter().map(|info| info_node(info, bar.header, pen));
    out = out.children(at_end(info.collect(), bar.end));
    out = out.children(boxes(bar, pen, hover));
    out.children(at_end(plan_box(bar, pen, hover), bar.end))
}

/// `nodes` of the bar's end, its info and PLAN box, as `end` shows them:
/// as they are, left out while held back, or in a layer faded that far
/// in, the zui opacity the overview and the lightbox fade with. Where
/// they are placed is the same either way.
fn at_end(nodes: Vec<Node>, end: BarEnd) -> Vec<Node> {
    match end {
        BarEnd::Shown => nodes,
        BarEnd::Hidden => Vec::new(),
        BarEnd::Fading(part) => vec![Node::stack()
            .place(Rect::default())
            .opacity(part)
            .children(nodes)],
    }
}

/// The close, `*` and expand boxes of `bar`.
fn boxes(bar: &BarLayout, pen: &Pen, hover: Option<Hit>) -> Vec<Node> {
    let mut out = Vec::new();
    if let Some(at) = bar.close {
        let at = lowered(at, pen);
        let over = hover == Some(Hit::Close(bar.pane));
        let arm = (pen.unit * 0.55).round();
        let cross = Rect::new(
            at.center_x() - arm,
            at.center_y() - arm,
            2.0 * arm,
            2.0 * arm,
        );
        out.extend(icon_box(at, (false, over), (glyphs::CLOSE, cross), pen));
    }
    out.extend(scope_box(bar, pen, hover));
    if let Some((at, expanded)) = bar.expand {
        let at = lowered(at, pen);
        let over = hover == Some(Hit::Expand(bar.pane));
        let icon = if expanded {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        out.extend(icon_box(
            at,
            (false, over),
            icon_glyph_at(icon, at, pen),
            pen,
        ));
    }
    out
}

/// The PLAN box of `bar`, lined faintly and shaded under the pointer.
fn plan_box(bar: &BarLayout, pen: &Pen, hover: Option<Hit>) -> Vec<Node> {
    let Some(at) = bar.plan else {
        return Vec::new();
    };
    let at = rect(lowered(at, pen));
    let over = hover == Some(Hit::Plan(bar.pane));
    vec![
        Node::stack()
            .class("panel-tab")
            .variant("full")
            .state(State::Hover, over)
            .place(at),
        Node::text(PLAN).class("panel-tab-label").place(at),
    ]
}

/// The `*` box and its label, in the accent while on.
fn scope_box(bar: &BarLayout, pen: &Pen, hover: Option<Hit>) -> Vec<Node> {
    if let Some((at, on)) = bar.scope {
        let at = lowered(at, pen);
        let over = hover == Some(Hit::Scope(bar.pane));
        let frame = Node::stack()
            .class("panel-icon-box")
            .state(State::Hover, over && !on)
            .place(rect(at));
        let label = Node::text(SideScope::BUTTON)
            .class("panel-icon")
            .state(State::Selected, on)
            .state(State::Hover, over && !on)
            .place(rect(at));
        return vec![frame, label];
    }
    Vec::new()
}

/// The icon an icon tab shows: the agents panel's ARCHIVE box,
/// INTEGRATIONS plug and BENCH tools, or HOST's computer.
fn tab_icon(tab: PaneTab) -> Icon {
    match tab {
        PaneTab::Agents(agents) => agents.icon(),
        PaneTab::Side(side) => side.icon(),
        _ => None,
    }
    .unwrap_or(Icon::Computer)
}

/// `icon` as a glyph whose square is worked out from its box.
fn icon_glyph(icon: Icon) -> (&'static str, Rect) {
    (icon_key(icon), Rect::default())
}

/// `icon` in the middle of the box `at`.
fn icon_glyph_at(icon: Icon, at: Rectangle, pen: &Pen) -> (&'static str, Rect) {
    (icon_key(icon), icon_at(at, pen.line))
}

/// An icon button's box at `at` and its glyph: the design system's
/// square with no border, filled under the pointer unless on, the glyph
/// in the accent while on. A glyph with no square of its own is put in
/// the middle of the box.
pub fn icon_box(
    at: Rectangle,
    (on, over): (bool, bool),
    (glyph, square): (&'static str, Rect),
    pen: &Pen,
) -> [Node; 2] {
    let hovered = over && !on;
    let square = if square == Rect::default() {
        icon_at(at, pen.line)
    } else {
        square
    };
    [
        Node::stack()
            .class("panel-icon-box")
            .state(State::Hover, hovered)
            .place(rect(at)),
        Node::icon(glyph)
            .class("panel-icon")
            .state(State::Selected, on)
            .state(State::Hover, hovered)
            .place(square),
    ]
}

/// A title in its faint box, or as an agent's header with no box.
fn title_nodes(title: &Boxed, pen: &Pen) -> Vec<Node> {
    let at = rect(lowered(title.rect, pen));
    let text = Node::text(title.text.clone())
        .class("panel-title-text")
        .place(at);
    match title.style {
        TitleStyle::Boxed => vec![
            Node::stack()
                .class("panel-title")
                .variant("boxed")
                .place(at),
            text,
        ],
        TitleStyle::AgentHeader => vec![text.variant("header")],
    }
}

/// The panel's info, right-aligned at the bar's end: in its own colour,
/// or in the ink on an agent's header.
fn info_node(info: &Info, header: bool, pen: &Pen) -> Node {
    let end = Rect::new(info.end.x, info.end.y + pen.top, 0.0, 0.0);
    let node = Node::text(info.text.clone()).class("panel-info").place(end);
    if header {
        node.variant("header")
    } else {
        node.tint(data_color(info.color))
    }
}

/// A labelled tab: its box, shaded under the pointer unless shown and
/// lined as the tab style says, its label, and the accent over the share
/// of it the swipe covers.
pub fn tab_nodes(
    strip: &TabStrip,
    label: &Labelled,
    hover: Option<PaneTab>,
    pen: &Pen,
) -> Vec<Node> {
    let at = lowered(label.rect, pen);
    let shown = strip.active == Some(label.tab);
    let style = style_variant(pen.palette.tab_style);
    let mut out = vec![
        Node::stack()
            .class("panel-tab")
            .variant(style)
            .state(State::Hover, hover == Some(label.tab) && !shown)
            .place(rect(at)),
        Node::text(label.text.clone())
            .class("panel-tab-label")
            .variant(style)
            .state(State::Selected, shown)
            .place(rect(at)),
    ];
    let line = pen.line;
    let share = strip.accent_share(label.tab);
    match pen.palette.tab_style {
        TabStyle::Full => {
            let strokes = share.map(|share| accent_strokes(at, share, line));
            out.extend(strokes.into_iter().flatten().map(accent));
        }
        TabStyle::Bottom => {
            let rule = bottom_stroke(at, (0.0, 1.0), line);
            out.extend(rule.map(|at| Node::stack().class("panel-tab-rule").place(at)));
            let lit = share.and_then(|share| bottom_stroke(at, share, line));
            out.extend(lit.map(accent));
        }
        TabStyle::Borderless => {}
    }
    out
}

/// An accent stroke at `at`.
fn accent(at: Rect) -> Node {
    Node::stack().class("panel-tab-accent").place(at)
}

/// The accent over the share `(from, to)` of the box at `at`, measured
/// from its left edge: its top and bottom strokes over that share, to the
/// pixel, and each side whose stroke the share reaches.
fn accent_strokes(at: Rectangle, (from, to): (f32, f32), line: f32) -> Vec<Rect> {
    let Some((left, right)) = share_edges(at, (from, to)) else {
        return Vec::new();
    };
    let mut out = vec![Rect::new(left, at.y, right - left, line)];
    out.extend(bottom_stroke(at, (from, to), line));
    if left < at.x + line {
        out.push(Rect::new(at.x, at.y, line, at.height));
    }
    if right > at.x + at.width - line {
        out.push(Rect::new(at.x + at.width - line, at.y, line, at.height));
    }
    out
}

/// The box's bottom stroke over the share `(from, to)` of it, measured
/// from its left edge, to the pixel.
fn bottom_stroke(at: Rectangle, share: (f32, f32), line: f32) -> Option<Rect> {
    let (left, right) = share_edges(at, share)?;
    Some(Rect::new(left, at.y + at.height - line, right - left, line))
}

/// The left and right pixel edges of the share `(from, to)` of the box
/// at `at`, when it covers any pixel.
fn share_edges(at: Rectangle, (from, to): (f32, f32)) -> Option<(f32, f32)> {
    let left = (at.x + from * at.width).round();
    let right = (at.x + to * at.width).round();
    (right > left).then_some((left, right))
}
