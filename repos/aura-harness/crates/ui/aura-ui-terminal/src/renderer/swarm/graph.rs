//! SWARM's graph drawn into the grid, the same in a terminal and on the
//! desktop (which paints the grid's box characters as shapes):
//!
//! ```text
//!   ╭─ 💻 this computer ───────────╮
//!   │ ●  CO coordinator       idle │
//!   │      Idle                    │
//!   ╰──────────────┬───────────────╯
//!                  │
//!        ┌─────────┴──────────┐
//!        ▼                    ▼
//!   ╭─ ☁ aura-r1 · ready ─╮  ╭─ ☁ aura-r3 ─────╮
//!   │ ⠋  R1 rust-e… working│  │ ●  R3 rust… held │
//!   │      Footer · buil…  │  │      Waiting for…│
//!   ╰──────────────────────╯  ╰──────────────────╯
//! ```
//!
//! Under the machines come the stops their work passes on the way to the
//! target branch, drawn as boxes of the same shape: each agent's branch
//! with its entry in the merge queue, the leaves of the queue's tree of
//! checks when it has one, the queue's runner with the entries under
//! test, and the target with its newest landings
//! (`app::swarm::graph::pipeline`).
//!
//! Wires go first, each cell joining every wire through it, then each
//! box's rounded frame with its title on the top border, then its slots,
//! then the tee where a wire leaves a border and the arrow where it
//! arrives. Each slot on screen is recorded for the pointer.

use super::node::node_line;
use super::pen::{columns, fit, Pen};
use crate::app::swarm::graph::layout::{junction, GraphLayout};
use crate::app::swarm::graph::model::{Machine, MachineKind, Slot, SlotFill, SlotState};
use crate::app::HoverTarget;
use crate::components::StatusDot;
use crate::host::PlacementView;
use crate::icon::Icon;
use crate::zui_look::cell_lines;
use crate::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::Frame;

/// Draw the graph in `area`, under SWARM's strip.
pub(super) fn render_graph(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        app.swarm_graph_mut().set_drawn(Vec::new());
        return;
    }
    app.refresh_swarm_graph(area.width);
    let origin = app.swarm_graph_mut().place(area);
    let pen = Pen { area, origin };
    let buf = frame.buffer_mut();
    let state = app.swarm_graph();
    let (graph, layout) = (state.graph(), state.layout());
    draw_wires(buf, pen, layout, theme);
    for (machine, rect) in graph.machines.iter().zip(&layout.boxes) {
        draw_frame(buf, pen, (machine, *rect), app.host_icons(), theme);
    }
    let mut drawn = Vec::new();
    for (at, &(machine, slot, rect)) in layout.slots.iter().enumerate() {
        let Some(slot) = graph.machines.get(machine).and_then(|m| m.slots.get(slot)) else {
            continue;
        };
        let Some(on_screen) = pen.screen_rect(rect) else {
            continue;
        };
        let hovered = app.hover() == Some(HoverTarget::SwarmSlot(at));
        if hovered && slot.fill.opens() {
            cell_lines::ground(
                buf,
                on_screen,
                Style::default().bg(theme.colors.surface_hover),
            );
        }
        draw_slot(buf, pen, (slot, rect), app, theme);
        drawn.push((on_screen, at));
    }
    draw_ends(buf, pen, layout, theme);
    app.swarm_graph_mut().set_drawn(drawn);
    let testing = app.swarm_graph_testing();
    app.swarm_mut()
        .note_graph_due(testing, std::time::Instant::now());
}

/// Every wire's cells, each the box character joining the wires through
/// it.
fn draw_wires(buf: &mut Buffer, pen: Pen, layout: &GraphLayout, theme: &Theme) {
    let style = Style::default().fg(theme.colors.muted);
    for (at, bits) in layout.wire_cells() {
        let mut symbol = [0u8; 4];
        pen.put(buf, at, junction(bits).encode_utf8(&mut symbol), style);
    }
}

/// The tee where each wire leaves its parent's border, and the arrow
/// over the box it goes to.
fn draw_ends(buf: &mut Buffer, pen: Pen, layout: &GraphLayout, theme: &Theme) {
    let style = Style::default().fg(theme.colors.muted);
    for wire in &layout.wires {
        if let (Some(&start), Some(&end)) = (wire.points.first(), wire.points.last()) {
            pen.put(buf, start, "┬", style);
            pen.put(buf, end, "▼", style);
        }
    }
}

/// A machine's rounded frame, its title on the top border: its mark, its
/// name and, muted, its state.
fn draw_frame(
    buf: &mut Buffer,
    pen: Pen,
    (machine, rect): (&Machine, Rect),
    icons: bool,
    theme: &Theme,
) {
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    let border = Style::default().fg(theme.colors.faint);
    let (left, right) = (rect.x, rect.right() - 1);
    let (top, bottom) = (rect.y, rect.bottom() - 1);
    for x in left + 1..right {
        pen.put(buf, (x, top), "─", border);
        pen.put(buf, (x, bottom), "─", border);
    }
    for y in top + 1..bottom {
        pen.put(buf, (left, y), "│", border);
        pen.put(buf, (right, y), "│", border);
    }
    for (at, corner) in [
        ((left, top), "╭"),
        ((right, top), "╮"),
        ((left, bottom), "╰"),
        ((right, bottom), "╯"),
    ] {
        pen.put(buf, at, corner, border);
    }
    draw_title(buf, pen, (machine, rect), icons, theme);
}

/// ` 💻 this computer · ready ` on the top border, after `╭─`: a machine
/// with its mark, a branch with a branch's, a leaf with none (it is a
/// worker on the runner's machine).
fn draw_title(
    buf: &mut Buffer,
    pen: Pen,
    (machine, rect): (&Machine, Rect),
    icons: bool,
    theme: &Theme,
) {
    let mark = match machine.kind {
        MachineKind::Local | MachineKind::Queue => PlacementView::Local.mark(icons),
        MachineKind::Cloud | MachineKind::Runner => PlacementView::Cloud.mark(icons),
        MachineKind::Branch | MachineKind::Target => Icon::Branch.glyph(icons).to_owned(),
        MachineKind::Leaf => String::new(),
    };
    let mark = mark.trim_end();
    let status = (machine.status.as_deref())
        .filter(|status| !status.is_empty())
        .map(|status| format!(" · {status}"))
        .unwrap_or_default();
    // `╭─` before, a blank and `─╮` after.
    let room = rect.width.saturating_sub(5);
    let x = rect.x + 2;
    let mut used = pen.write(buf, (x, rect.y), (" ", room), Style::default());
    let mark_style = Style::default().fg(crate::design::icon_color(theme));
    used += pen.write(buf, (x + used, rect.y), (mark, room - used), mark_style);
    if !mark.is_empty() {
        used += pen.write(
            buf,
            (x + used, rect.y),
            (" ", room.saturating_sub(used)),
            Style::default(),
        );
    }
    let left = room.saturating_sub(used);
    let name = fit(&machine.name, left);
    let name_style = Style::default().fg(theme.colors.list_primary);
    used += pen.write(buf, (x + used, rect.y), (&name, left), name_style);
    let left = room.saturating_sub(used);
    let status = fit(&status, left);
    used += pen.write(buf, (x + used, rect.y), (&status, left), muted(theme));
    pen.write(buf, (x + used, rect.y), (" ", 1), Style::default());
}

/// A slot's two rows: its icon, code and agent with its state's word at
/// the right end; then what it does, and who runs it when that is on
/// another machine.
fn draw_slot(buf: &mut Buffer, pen: Pen, (slot, rect): (&Slot, Rect), app: &App, theme: &Theme) {
    let (glyph, glyph_color) = slot_icon(app, slot, theme);
    let indent = u16::try_from(slot.depth * 2).unwrap_or(u16::MAX);
    let (x, y) = (rect.x + 1, rect.y);
    let end = rect.right().saturating_sub(1);
    let word = slot.said();
    let word_x = end.saturating_sub(columns(word));
    pen.write(
        buf,
        (word_x, y),
        (word, columns(word)),
        word_style(slot.state, theme),
    );
    let name_x = x.saturating_add(indent);
    pen.write(
        buf,
        (name_x, y),
        (&glyph, 2),
        Style::default().fg(glyph_color),
    );
    let text_x = name_x + 3;
    let room = word_x.saturating_sub(text_x + 1);
    draw_name(buf, pen, (slot, text_x, y), room, theme);
    let (line, color) = slot_line(app, slot, theme);
    let room = end.saturating_sub(text_x);
    let line = fit(&line, room);
    pen.write(
        buf,
        (text_x, y + 1),
        (&line, room),
        Style::default().fg(color),
    );
}

/// A slot's code and agent from canvas cell `(x, y)` on, in `room`
/// columns.
fn draw_name(
    buf: &mut Buffer,
    pen: Pen,
    (slot, x, y): (&Slot, u16, u16),
    room: u16,
    theme: &Theme,
) {
    let code = fit(&slot.code, room);
    let primary = Style::default().fg(theme.colors.list_primary);
    let mut used = pen.write(buf, (x, y), (&code, room), primary);
    if !code.is_empty() {
        used += pen.write(
            buf,
            (x + used, y),
            (" ", room.saturating_sub(used)),
            primary,
        );
    }
    let who = if slot.fill == SlotFill::Empty {
        "no agents"
    } else {
        &slot.who
    };
    let left = room.saturating_sub(used);
    pen.write(buf, (x + used, y), (&fit(who, left), left), muted(theme));
}

/// What a slot's second row says, and in which color: an agent's as its
/// list row's, then `← CODE` when it is run from another machine; the
/// runner's merge; an entry's progress and place; why the target is
/// broken or held, in the color of that.
fn slot_line(app: &App, slot: &Slot, theme: &Theme) -> (String, Color) {
    let (mut line, color) = match &slot.fill {
        SlotFill::Node(node) => app
            .swarm()
            .tree()
            .nodes
            .get(*node)
            .and_then(|node| node_line(app, node, theme))
            .unwrap_or_else(|| (String::new(), theme.colors.muted)),
        SlotFill::Target { line } => {
            let color = match slot.state {
                SlotState::Failed => crate::renderer::failure_color(theme),
                SlotState::Held => theme.colors.warning,
                _ => theme.colors.muted,
            };
            (line.clone(), color)
        }
        SlotFill::Runner { line } | SlotFill::Entry { line, .. } | SlotFill::Note { line } => {
            (line.clone(), theme.colors.muted)
        }
        SlotFill::Empty => (String::new(), theme.colors.muted),
    };
    if let Some(parent) = &slot.parent_code {
        line = format!("← {parent} · {line}");
    }
    (line.trim_end_matches(" · ").to_owned(), color)
}

/// A slot's icon: the spinner while its agent works or starts, else its
/// dot.
fn slot_icon(app: &App, slot: &Slot, theme: &Theme) -> (String, Color) {
    let dot = |dot: StatusDot| (dot.glyph().to_owned(), dot.color(theme));
    match slot.state {
        SlotState::Working | SlotState::Starting => {
            let key = match &slot.fill {
                SlotFill::Node(node) => (app.swarm().tree().nodes.get(*node))
                    .map_or(slot.code.as_str(), |node| node.id.as_str()),
                _ => slot.code.as_str(),
            };
            (app.spinner_char_for(key).to_owned(), theme.colors.muted)
        }
        SlotState::Held => (StatusDot::Waiting.glyph().to_owned(), theme.colors.warning),
        SlotState::Failed => dot(StatusDot::Failed),
        SlotState::Idle => dot(StatusDot::Waiting),
        SlotState::Landed => dot(StatusDot::Ok),
        SlotState::Empty => dot(StatusDot::Off),
    }
}

/// The color of a state's word.
fn word_style(state: SlotState, theme: &Theme) -> Style {
    let color = match state {
        SlotState::Working => theme.colors.success,
        SlotState::Starting => theme.colors.list_secondary,
        SlotState::Held => theme.colors.warning,
        SlotState::Failed => crate::renderer::failure_color(theme),
        SlotState::Idle | SlotState::Landed | SlotState::Empty => theme.colors.muted,
    };
    Style::default().fg(color)
}

fn muted(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.muted)
}
