//! The canvas in a terminal: box cards on the grid, right-angled edges in
//! box characters, and three detail levels in place of a real zoom.
//!
//! ```text
//!  ╔═ ⚡ schedule ══════════╗      ┌─ @ rust-engineer ─────┐
//!  ║ 0 9 * * *             ║─┐    │ ☁ cloud               │
//!  ║ ○                     ║ └───▸│ ✔ done                │
//!  ╚═══════════════════════╝      └───────────────────────┘
//! ```
//!
//! - **Full** (zoom 1): the whole card. The ignition has a double border
//!   and its trigger; an agent node its kind, its placement and the run's
//!   status.
//! - **Compact** (zoom 0.5): a row per node, its icon, name and status.
//! - **Map** (zoom 0.25): a cell per node, its status.
//!
//! Every mark is a kit icon ([`aura_ui::icon::Icon`]) in its terminal
//! glyph: the node's ([`icon`]), its status ([`RunStatus::icon`], or
//! [`Icon::Idle`] before a run reaches it) and a wire's head
//! ([`Icon::WireEnd`]). The desktop window stamps the same icons.
//!
//! A node being moved is drawn where it is held, over the others, its
//! edges routed to it there, and the lines it snapped to dotted in the
//! accent (`┊` and `┈`) under the cards.
//!
//! Only the nodes and edges in view are drawn, found through the index.

use super::editor::{Editor, Gesture, Selected};
use super::graph::{Node, NodeKind, Placement};
use super::index::Hit;
use super::run::RunStatus;
use super::view::{CanvasRect, Detail, View};
use crate::Theme;
use aura_ui::icon::Icon;
use aura_ui_widgets::zui_look::cell_lines;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

/// What the ignition is marked with.
pub const IGNITION_MARK: &str = Icon::Ignition.fallback();
/// What an agent node is marked with.
pub const AGENT_MARK: &str = Icon::Agent.fallback();

/// How node `node` stands in the run shown, if one is.
pub type StatusOf<'a> = &'a dyn Fn(&Node) -> Option<RunStatus>;

/// Draw `editor`'s canvas into `buf`, in `editor.view.area`.
pub fn draw(buf: &mut Buffer, editor: &Editor, status: StatusOf<'_>, theme: &Theme) {
    draw_edges(buf, editor, theme);
    draw_guides(buf, editor, theme);
    draw_nodes(buf, editor, status, theme);
    draw_wire(buf, editor, theme);
}

/// The edges in view, from the index's routes: a moved node's follow it.
fn draw_edges(buf: &mut Buffer, editor: &Editor, theme: &Theme) {
    let view = editor.view;
    let index = editor.index();
    let muted = Style::default().fg(theme.colors.muted);
    let rewired = match editor.gesture() {
        Some(&Gesture::Connect { rewires, .. }) => rewires,
        _ => None,
    };
    // An edge picked up by its end is drawn as the gesture's wire.
    for edge in index
        .edges_in(view.visible())
        .into_iter()
        .filter(|&e| Some(e) != rewired)
    {
        let style = if editor.selected() == Some(Selected::Edge(edge)) {
            Style::default().fg(theme.colors.primary)
        } else if editor.hovered_edge() == Some(edge) {
            Style::default().fg(theme.colors.foreground)
        } else {
            muted
        };
        if let Some(route) = index.route(edge) {
            draw_route(buf, view, &route.points, style);
        }
    }
}

/// The nodes in view, each where the index has it.
fn draw_nodes(buf: &mut Buffer, editor: &Editor, status: StatusOf<'_>, theme: &Theme) {
    let (view, index) = (editor.view, editor.index());
    // The node being moved is drawn where it is held, over the others.
    let held = match editor.gesture() {
        Some(&Gesture::Move { index, .. }) => Some(index),
        _ => None,
    };
    let mut nodes = index.nodes_in(view.visible());
    if let Some(at) = nodes.iter().position(|&n| Some(n) == held) {
        let node = nodes.remove(at);
        nodes.push(node);
    }
    for node in nodes {
        let (Some(graph_node), Some(rect)) = (editor.graph().nodes.get(node), index.rect(node))
        else {
            continue;
        };
        let looks = Looks {
            selected: editor.selected() == Some(Selected::Node(node)),
            hovered: matches!(editor.hover(), Some(Hit::Node(n) | Hit::Port(n) | Hit::InPort(n)) if n == node),
        };
        draw_node(
            buf,
            view,
            (graph_node, (rect.x, rect.y)),
            status(graph_node),
            looks,
            theme,
        );
    }
}

/// How a node is lit.
#[derive(Debug, Clone, Copy, Default)]
struct Looks {
    selected: bool,
    hovered: bool,
}

/// An edge being drawn from an out-pin.
fn draw_wire(buf: &mut Buffer, editor: &Editor, theme: &Theme) {
    let style = Style::default().fg(theme.colors.primary);
    if let Some(Gesture::Connect { from, to, .. }) = editor.gesture() {
        if let Some(rect) = editor.index().rect(*from) {
            let start = (rect.right(), rect.y + rect.height / 2);
            let points = [start, (to.0, start.1), *to];
            draw_route(buf, editor.view, &points, style);
        }
    }
}

/// The lines a moved node snapped to, dotted in the accent, along the
/// cells of the borders or middles they join; the cards cover them.
fn draw_guides(buf: &mut Buffer, editor: &Editor, theme: &Theme) {
    let style = Style::default().fg(theme.colors.primary);
    let visible = editor.view.visible();
    for guide in editor.guides() {
        let (low, high) = if guide.vertical {
            (visible.y, visible.bottom())
        } else {
            (visible.x, visible.right())
        };
        let from = cell_of(guide.from).max(low);
        let to = cell_of(guide.to.ceil()).min(high);
        for along in from..to {
            let (at, glyph) = if guide.vertical {
                ((guide.cell, along), "\u{250a}")
            } else {
                ((along, guide.cell), "\u{2508}")
            };
            put(buf, editor.view, at, glyph, style);
        }
    }
}

/// Canvas position `value` as a cell, never below 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn cell_of(value: f32) -> u16 {
    value.floor().clamp(0.0, f32::from(u16::MAX)) as u16
}

/// Screen cell of canvas cell `at`, when it is in the canvas's area.
fn screen(view: View, at: (u16, u16)) -> Option<(u16, u16)> {
    let (x, y) = view.screen_of((f32::from(at.0), f32::from(at.1)));
    let area = view.area;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (x, y) = (x.floor() as i32, y.floor() as i32);
    let x = u16::try_from(x).ok().filter(|&x| x < area.width)?;
    let y = u16::try_from(y).ok().filter(|&y| y < area.height)?;
    Some((area.x + x, area.y + y))
}

/// Set `symbol` at canvas cell `at`, if it is on screen.
fn put(buf: &mut Buffer, view: View, at: (u16, u16), symbol: &str, style: Style) {
    if let Some(at) = screen(view, at) {
        cell_lines::plot(buf, at, symbol, style);
    }
}

/// A right-angled route through `points`, its last cell an arrowhead.
fn draw_route(buf: &mut Buffer, view: View, points: &[(u16, u16)], style: Style) {
    let route = super::route::Route {
        points: points.to_vec(),
    };
    let cells: Vec<(u16, u16)> = route.cells().collect();
    for (i, &at) in cells.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| cells[i]);
        let after = cells.get(i + 1).copied();
        let glyph = if after.is_none() {
            Icon::WireEnd.fallback()
        } else {
            corner(before, at, after.unwrap_or(at))
        };
        put(buf, view, at, glyph, style);
    }
}

/// The box character joining a route's cell `at` to its neighbours.
fn corner(before: Option<(u16, u16)>, at: (u16, u16), after: (u16, u16)) -> &'static str {
    let across = |a: (u16, u16)| a.1 == at.1 && a.0 != at.0;
    let Some(before) = before else {
        return if across(after) {
            "\u{2500}"
        } else {
            "\u{2502}"
        };
    };
    match (across(before), across(after)) {
        (true, true) => "\u{2500}",
        (false, false) => "\u{2502}",
        _ => {
            let other = if across(before) { after } else { before };
            let side = if across(before) { before } else { after };
            match (side.0 < at.0, other.1 > at.1) {
                (true, true) => "\u{2510}",
                (true, false) => "\u{2518}",
                (false, true) => "\u{250c}",
                (false, false) => "\u{2514}",
            }
        }
    }
}

/// Node `node`, drawn with its corner at canvas cell `at`, at the detail
/// the zoom draws.
fn draw_node(
    buf: &mut Buffer,
    view: View,
    (node, at): (&Node, (u16, u16)),
    status: Option<RunStatus>,
    looks: Looks,
    theme: &Theme,
) {
    let (glyph, color) = status_mark(status, theme);
    let border = border_style(node, looks, theme);
    match view.detail() {
        Detail::Map => put(buf, view, at, glyph, Style::default().fg(color)),
        Detail::Compact => {
            // A row of screen cells: the text keeps its letters whole.
            let Some((x, y)) = screen(view, at) else {
                return;
            };
            let width = view.area.right().saturating_sub(x);
            let room = usize::from(width.min(super::view::NODE_W / 2));
            let text = format!("{} {}", mark(node), title(node));
            let shown = u16::try_from(room.saturating_sub(2)).unwrap_or(u16::MAX);
            cell_lines::write(buf, (x, y), &text, shown, border);
            let end = x + u16::try_from(room.saturating_sub(1)).unwrap_or(0);
            if end < buf.area.right() && y < buf.area.bottom() {
                cell_lines::plot(buf, (end, y), glyph, Style::default().fg(color));
            }
        }
        Detail::Full => draw_card(buf, view, (node, at), (status, border), theme),
    }
}

/// The full card: border, title, second line and status dot.
fn draw_card(
    buf: &mut Buffer,
    view: View,
    (node, at): (&Node, (u16, u16)),
    (status, border): (Option<RunStatus>, Style),
    theme: &Theme,
) {
    let rect = CanvasRect::node(at);
    draw_border(buf, view, rect, (node.is_ignition(), border));
    let head = format!(" {} {} ", mark(node), title(node));
    draw_text(buf, view, (rect.x + 2, rect.y), &head, border);
    let fg = Style::default().fg(theme.colors.foreground);
    draw_text(buf, view, (rect.x + 2, rect.y + 1), &subtitle(node), fg);
    let (glyph, color) = status_mark(status, theme);
    let label = status.map_or("", RunStatus::label);
    put(
        buf,
        view,
        (rect.x + 2, rect.y + 3),
        glyph,
        Style::default().fg(color),
    );
    draw_text(buf, view, (rect.x + 4, rect.y + 3), label, fg);
}

/// A node's status icon in its terminal glyph, and its color: idle and
/// muted before a run reaches it.
fn status_mark(status: Option<RunStatus>, theme: &Theme) -> (&'static str, Color) {
    match status {
        Some(status) => (status.icon().fallback(), status.color(theme)),
        None => (Icon::Idle.fallback(), theme.colors.muted),
    }
}

/// A node's border: double for the ignition, rounded for an agent, its
/// inside cleared.
fn draw_border(buf: &mut Buffer, view: View, rect: CanvasRect, (double, border): (bool, Style)) {
    let (h, v, corners) = if double {
        (
            "\u{2550}",
            "\u{2551}",
            ["\u{2554}", "\u{2557}", "\u{255a}", "\u{255d}"],
        )
    } else {
        (
            "\u{2500}",
            "\u{2502}",
            ["\u{256d}", "\u{256e}", "\u{2570}", "\u{256f}"],
        )
    };
    let (right, bottom) = (rect.right() - 1, rect.bottom() - 1);
    for x in rect.x..=right {
        for y in rect.y..=bottom {
            let edge_x = x == rect.x || x == right;
            let edge_y = y == rect.y || y == bottom;
            let glyph = match (x == rect.x, x == right, y == rect.y, y == bottom) {
                (true, _, true, _) => corners[0],
                (_, true, true, _) => corners[1],
                (true, _, _, true) => corners[2],
                (_, true, _, true) => corners[3],
                _ if edge_y => h,
                _ if edge_x => v,
                _ => " ",
            };
            put(buf, view, (x, y), glyph, border);
        }
    }
}

/// `text` from canvas cell `at` onward, a character a cell, cut at the
/// node's right border.
fn draw_text(buf: &mut Buffer, view: View, at: (u16, u16), text: &str, style: Style) {
    let room = usize::from(super::view::NODE_W.saturating_sub(4));
    for (i, ch) in text.chars().take(room).enumerate() {
        let x = at.0.saturating_add(u16::try_from(i).unwrap_or(u16::MAX));
        let mut tmp = [0; 4];
        put(buf, view, (x, at.1), ch.encode_utf8(&mut tmp), style);
    }
}

fn border_style(node: &Node, looks: Looks, theme: &Theme) -> Style {
    let color: Color = match (looks.selected, looks.hovered, node.is_ignition()) {
        (true, _, _) => theme.colors.primary,
        (false, true, _) => theme.colors.foreground,
        (false, false, true) => theme.colors.success,
        (false, false, false) => theme.colors.muted,
    };
    Style::default().fg(color)
}

/// The node's kit icon: the ignition's flash, or an agent's bot.
#[must_use]
pub const fn icon(node: &Node) -> Icon {
    if node.is_ignition() {
        Icon::Ignition
    } else {
        Icon::Agent
    }
}

/// What the node's mark is in a terminal: its icon's glyph.
#[must_use]
pub const fn mark(node: &Node) -> &'static str {
    icon(node).fallback()
}

/// Its title: the trigger's kind, or the permanent agent.
#[must_use]
pub fn title(node: &Node) -> String {
    match &node.kind {
        NodeKind::Ignition(trigger) => trigger.label().to_string(),
        NodeKind::Agent(step) => step.definition.clone(),
    }
}

/// Its second line: the trigger's setting, or where the agent runs.
#[must_use]
pub fn subtitle(node: &Node) -> String {
    match &node.kind {
        NodeKind::Ignition(trigger) => trigger.setting().to_string(),
        NodeKind::Agent(step) => match step.placement {
            Placement::Cloud => format!("{} cloud", crate::host::PlacementView::Cloud.mark(false)),
            Placement::Local => "local".to_string(),
        },
    }
}

/// The screen area canvas rectangle `rect` covers, clipped to the view.
#[must_use]
pub fn screen_rect(view: View, rect: CanvasRect) -> Option<Rect> {
    let top_left = screen(view, (rect.x, rect.y))?;
    let (w, h) = view.screen_of((f32::from(rect.right()), f32::from(rect.bottom())));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (w, h) = (w.ceil().max(1.0) as u16, h.ceil().max(1.0) as u16);
    let area = view.area;
    Some(Rect::new(
        top_left.0,
        top_left.1,
        (area.x + w)
            .min(area.right())
            .saturating_sub(top_left.0)
            .max(1),
        (area.y + h)
            .min(area.bottom())
            .saturating_sub(top_left.1)
            .max(1),
    ))
}
