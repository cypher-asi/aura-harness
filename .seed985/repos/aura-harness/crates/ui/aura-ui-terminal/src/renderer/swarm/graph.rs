//! SWARM's graph drawn into the grid, the same in a terminal and on the
//! desktop (which paints the grid's box characters as shapes):
//!
//! ```text
//!   ╭─ 💻  this computer · ready ──────────────╮
//!   │ ●  CO  coordinator                       │
//!   │    idle                                  │
//!   ╰────────────────────┬─────────────────────╯
//!                        │
//!        ┌───────────────┴──────────────────┐
//!        ▼                                  ▼
//!   ╭─ ☁   aura-r1 · ready ───────────╮  ╭─ ☁   aura-r3 ────────────────────╮
//!   │ ⠋  R1  rust-engineer            │  │ ●  R3  rust-engineer             │
//!   │    working                      │  │    held                          │
//!   │    ← LE · Footer · building 2/5 │  │    Waiting for sign-in · account │
//!   ╰─────────────────────────────────╯  │    unknown                       │
//!                                        ╰──────────────────────────────────╯
//! ```
//!
//! Every icon, a box's in its title and a slot's before its words, sits
//! in the icon column the list rows have (`design::ICON_COLUMNS`, then
//! `design::ICON_GAP`), so the words keep the same room from it. A slot
//! is drawn by [`super::slot`], one fact a line.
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
//! arrives. Each slot on screen is recorded for the pointer, and the
//! cells the graph was drawn in kept, to find which nothing covers once
//! the frame is drawn.

use super::node::node_line;
use super::pen::{fit, Pen};
use super::slot::draw_slot;
use crate::app::swarm::graph::layout::{junction, GraphLayout};
use crate::app::swarm::graph::model::{Machine, MachineKind};
use crate::app::swarm::graph::text::{self, BoxText};
use crate::app::HoverTarget;
use crate::design::{ICON_COLUMNS, ICON_GAP};
use crate::host::PlacementView;
use crate::icon::Icon;
use crate::zui_look::cell_lines;
use crate::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::Frame;

/// Draw the graph in `area`, under SWARM's strip.
pub(super) fn render_graph(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        app.swarm_graph_mut().set_drawn(Vec::new());
        return;
    }
    app.refresh_swarm_graph();
    let texts = measure(app, theme);
    app.swarm_graph_mut().lay_out(&texts, area.width);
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
        let detail = layout.details.get(at).map_or(&[][..], Vec::as_slice);
        draw_slot(buf, pen, (slot, rect, detail), app, theme);
        drawn.push((on_screen, at));
    }
    draw_ends(buf, pen, layout, theme);
    app.swarm_graph_mut().set_drawn(drawn);
    app.swarm_graph_mut().keep_painted(frame.buffer_mut(), area);
    let testing = app.swarm_graph_testing();
    app.swarm_mut()
        .note_graph_due(testing, std::time::Instant::now());
}

/// What each box and slot of the graph as last built says, measured.
fn measure(app: &App, theme: &Theme) -> Vec<BoxText> {
    let tree = app.swarm().tree();
    let line = |node: usize| {
        let node = tree.nodes.get(node)?;
        node_line(app, node, theme).map(|(line, _)| line)
    };
    text::measure(app.swarm_graph().graph(), &line)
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

/// ` 💻  this computer · ready ` on the top border, after `╭─`: a machine
/// with its mark, a branch with a branch's, each in the icon column; a
/// leaf with none (it is a worker on the runner's machine).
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
    // `╭─` and a blank before, a blank and `─╮` after.
    let room = rect.width.saturating_sub(6);
    let y = rect.y;
    let x = rect.x + 3;
    pen.write(buf, (x - 1, y), (" ", 1), Style::default());
    let mut used = 0;
    if !mark.is_empty() {
        let column = to_u16(ICON_COLUMNS + ICON_GAP).min(room);
        let mark_style = Style::default().fg(crate::design::icon_color(theme));
        let taken = pen.write(buf, (x, y), (mark, column), mark_style);
        let blank = " ".repeat(usize::from(column.saturating_sub(taken)));
        pen.write(buf, (x + taken, y), (&blank, column), Style::default());
        used = column;
    }
    let left = room.saturating_sub(used);
    let name = fit(&machine.name, left);
    let name_style = Style::default().fg(theme.colors.list_primary);
    used += pen.write(buf, (x + used, y), (&name, left), name_style);
    let left = room.saturating_sub(used);
    let status = fit(&text::title_status(machine.status.as_deref()), left);
    let muted = Style::default().fg(theme.colors.muted);
    used += pen.write(buf, (x + used, y), (&status, left), muted);
    pen.write(buf, (x + used, y), (" ", 1), Style::default());
}

fn to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}
