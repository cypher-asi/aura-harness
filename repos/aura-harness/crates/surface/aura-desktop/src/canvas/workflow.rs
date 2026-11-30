//! An open workflow's canvas as the window draws it, in place of the box
//! characters the terminal draws it with: the same nodes on the same grid
//! of canvas cells and the same right-angled routes between them, but
//! zoomed by any amount (`View::zoom`), panned by any fraction of a cell,
//! and a node being dragged follows the pointer pixel by pixel until it
//! drops onto a whole cell. It is drawn only where the terminal UI left
//! the canvas blank (`HostedWorkflow::clip`), so menus stay over it.
//!
//! Only what is on screen is drawn, found through the canvas's index.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use super::{clipped, Colors, GREEK_BELOW};
use crate::geom::{rgba, Color, Point};
use crate::grid::Metrics;
use crate::scene::{fill, Layers};
use crate::text::{Align, Face, Label, Shaping, TextSystem};
use aura_ui_terminal::canvas::{
    CanvasRect, Gesture, Hit, Node, NodeKind, Placement, RunStatus, Selected,
};
use aura_ui_terminal::components::StatusDot;
use aura_ui_terminal::HostedWorkflow;
use unicode_width::UnicodeWidthStr;

/// The open workflow's canvas, as its UI last rendered it.
pub struct WorkflowCanvas<'a> {
    pub hosted: HostedWorkflow<'a>,
    pub colors: Colors,
    /// The pointer, in window pixels, while it is over the grid: a node
    /// being dragged is drawn under it
    pub pointer: Option<Point>,
}

impl WorkflowCanvas<'_> {
    /// The canvas's quads, the grid's top-left corner at `origin`.
    #[allow(clippy::cast_possible_truncation)]
    pub fn quads(&self, text: &mut TextSystem, metrics: Metrics, origin: Point, out: &mut Layers) {
        let cell = metrics.cell;
        let view = self.hosted.editor.view;
        let mut drawn = Layers::default();
        let area = self.hosted.area;
        Pen {
            canvas: self,
            text,
            metrics,
            out: &mut drawn,
            left: origin.x + f32::from(area.x) * cell.width,
            top: origin.y + f32::from(area.y) * cell.height,
            pan: view.pan,
            zoom: view.zoom,
            size: (cell.width * view.zoom, cell.height * view.zoom),
        }
        .draw();
        let edge = |at: f32, cells: u16, size: f32| (at + f32::from(cells) * size).round() as i32;
        let clip: Vec<[i32; 4]> = self
            .hosted
            .clip
            .iter()
            .map(|rect| {
                [
                    edge(origin.x, rect.x, cell.width),
                    edge(origin.y, rect.y, cell.height),
                    edge(origin.x, rect.right(), cell.width),
                    edge(origin.y, rect.bottom(), cell.height),
                ]
            })
            .collect();
        for (quads, into) in [(&drawn.under, &mut out.under), (&drawn.over, &mut out.over)] {
            for quad in quads {
                into.extend(clip.iter().filter_map(|rect| clipped(quad, *rect)));
            }
        }
    }
}

struct Pen<'a, 'b> {
    canvas: &'a WorkflowCanvas<'a>,
    text: &'b mut TextSystem,
    metrics: Metrics,
    out: &'b mut Layers,
    /// Pixel of the canvas area's left and top edges
    left: f32,
    top: f32,
    /// Canvas cell at the area's top left
    pan: (f32, f32),
    zoom: f32,
    /// Pixels of a canvas cell, across and down
    size: (f32, f32),
}

impl Pen<'_, '_> {
    /// The pixel column of canvas column `x`, which may be a fraction.
    fn x(&self, x: f32) -> f32 {
        self.left + (x - self.pan.0) * self.size.0
    }

    fn y(&self, y: f32) -> f32 {
        self.top + (y - self.pan.1) * self.size.1
    }

    /// Width of lines, in whole pixels.
    fn line(&self) -> f32 {
        (self.metrics.font_size * self.zoom / 14.0).round().max(1.0)
    }

    fn draw(&mut self) {
        let editor = self.canvas.hosted.editor;
        let index = editor.index();
        let visible = editor.view.visible();
        for edge in index.edges_in(visible) {
            let selected = editor.selected() == Some(Selected::Edge(edge));
            self.edge(edge, selected);
        }
        if let Some(Gesture::Connect { from, to }) = editor.gesture() {
            self.loose_edge(*from, *to);
        }
        for node in index.nodes_in(visible) {
            self.node(node);
        }
    }

    /// Edge `edge` along its route, ending in an arrowhead at its target.
    fn edge(&mut self, edge: usize, selected: bool) {
        let Some(route) = self.canvas.hosted.editor.index().route(edge) else {
            return;
        };
        let colors = self.canvas.colors;
        let color = if selected {
            colors.primary
        } else {
            colors.muted
        };
        let points: Vec<(f32, f32)> = route
            .points
            .iter()
            .map(|&(x, y)| (self.x(f32::from(x) + 0.5), self.y(f32::from(y) + 0.5)))
            .collect();
        self.path(&points, color);
        if let Some(&(x, y)) = points.last() {
            self.arrowhead((x, y), color);
        }
    }

    /// The edge being drawn from node `from`'s port to canvas cell `to`.
    fn loose_edge(&mut self, from: usize, to: (u16, u16)) {
        let Some(rect) = self.canvas.hosted.editor.index().rect(from) else {
            return;
        };
        // A one-cell target whose left border is the pointer's cell.
        let target = CanvasRect {
            x: to.0.saturating_add(1),
            y: to.1,
            width: 1,
            height: 1,
        };
        let route = aura_ui_terminal::canvas::route::route(rect, target);
        let points: Vec<(f32, f32)> = route
            .points
            .iter()
            .map(|&(x, y)| (self.x(f32::from(x) + 0.5), self.y(f32::from(y) + 0.5)))
            .collect();
        let color = self.canvas.colors.primary;
        self.path(&points, color);
    }

    /// Straight stretches between `points`, across or down.
    fn path(&mut self, points: &[(f32, f32)], color: Color) {
        let width = self.line();
        let half = (width / 2.0).floor();
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let (left, right) = (x0.min(x1).round(), x0.max(x1).round());
            let (top, bottom) = (y0.min(y1).round(), y0.max(y1).round());
            fill(
                &mut self.out.under,
                left - half,
                top - half,
                right - left + width,
                bottom - top + width,
                color,
            );
        }
    }

    /// An arrowhead pointing right, its tip at `(x, y)`: rows narrowing to
    /// the tip, a pixel each.
    #[allow(clippy::cast_possible_truncation)] // a cell's width, at most a few hundred
    fn arrowhead(&mut self, (x, y): (f32, f32), color: Color) {
        let reach = (self.size.0 * 0.9).round().max(3.0);
        let rows = (reach / 2.0).ceil() as i32;
        for row in -rows..=rows {
            let long = reach * (1.0 - row.unsigned_abs() as f32 / (rows as f32 + 1.0));
            fill(
                &mut self.out.under,
                (x + self.size.0 * 0.5 - long).round(),
                (y + row as f32).round(),
                long.round().max(1.0),
                1.0,
                color,
            );
        }
    }

    /// Node `index`: at its cell, or under the pointer while it is dragged.
    fn node(&mut self, index: usize) {
        let editor = self.canvas.hosted.editor;
        let Some(node) = editor.graph().nodes.get(index) else {
            return;
        };
        let Some(rect) = editor.index().rect(index) else {
            return;
        };
        let (mut left, mut top) = (self.x(f32::from(rect.x)), self.y(f32::from(rect.y)));
        if let (
            Some(Gesture::Move {
                index: moving,
                grip,
                ..
            }),
            Some(pointer),
        ) = (editor.gesture(), self.canvas.pointer)
        {
            if *moving == index {
                // Smoothly under the pointer, held where it was grabbed.
                left = pointer.x - (f32::from(grip.0) + 0.5) * self.size.0;
                top = pointer.y - (f32::from(grip.1) + 0.5) * self.size.1;
            }
        }
        let (width, height) = (
            f32::from(rect.width) * self.size.0,
            f32::from(rect.height) * self.size.1,
        );
        let (left, top) = (left.round(), top.round());
        let border = self.border_color(index, node);
        self.frame(
            (left, top, width.round(), height.round()),
            border,
            node.is_ignition(),
        );
        self.labels(node, (left, top));
    }

    fn border_color(&self, index: usize, node: &Node) -> Color {
        let editor = self.canvas.hosted.editor;
        let colors = self.canvas.colors;
        if editor.selected() == Some(Selected::Node(index)) {
            colors.primary
        } else if matches!(editor.hover(), Some(Hit::Node(i) | Hit::Port(i)) if i == index) {
            colors.fg
        } else if node.is_ignition() {
            colors.success
        } else {
            colors.muted
        }
    }

    /// A node's card: filled, its border rounded at the corners by a pixel
    /// a side of the line; the ignition's border is doubled.
    fn frame(
        &mut self,
        (left, top, width, height): (f32, f32, f32, f32),
        border: Color,
        double: bool,
    ) {
        let edge = self.line();
        let round = edge.max(2.0);
        let bg = self.canvas.colors.bg;
        let out = &mut self.out.under;
        fill(out, left + round, top, width - 2.0 * round, height, bg);
        fill(out, left, top + round, width, height - 2.0 * round, bg);
        let ring = |out: &mut Vec<_>, inset: f32| {
            let (l, t, w, h) = (
                left + inset,
                top + inset,
                width - 2.0 * inset,
                height - 2.0 * inset,
            );
            fill(out, l + round, t, w - 2.0 * round, edge, border);
            fill(out, l + round, t + h - edge, w - 2.0 * round, edge, border);
            fill(out, l, t + round, edge, h - 2.0 * round, border);
            fill(out, l + w - edge, t + round, edge, h - 2.0 * round, border);
        };
        ring(out, 0.0);
        if double {
            ring(out, edge * 2.0);
        }
    }

    /// The node's text: its mark and name, its setting or placement, and
    /// the run's status of it.
    fn labels(&mut self, node: &Node, (left, top): (f32, f32)) {
        let colors = self.canvas.colors;
        let (head, second) = match &node.kind {
            NodeKind::Ignition(trigger) => (
                format!("\u{26a1} {}", trigger.label()),
                trigger.setting().to_string(),
            ),
            NodeKind::Agent(step) => (
                format!("\u{25c6} {}", step.definition),
                match step.placement {
                    Placement::Cloud => "\u{2601} cloud".to_string(),
                    Placement::Local => "local".to_string(),
                },
            ),
        };
        let status = self
            .canvas
            .hosted
            .run
            .and_then(|run| run.status_of(&node.id));
        let idle = (StatusDot::Off.glyph(), "idle", colors.muted);
        let (glyph, word, color) = status.map_or(idle, |s| status_look(s, colors));
        let size = self.size;
        let at = |row: f32| (left + 2.0 * size.0, top + row * size.1);
        self.write(&head, at(1.0), colors.fg);
        self.write(&second, at(2.0), colors.muted);
        self.write(&format!("{glyph} {word}"), at(3.0), color);
    }

    /// `text` with its top left at pixel `(x, y)`; a bar when zoomed out.
    fn write(&mut self, text: &str, (x, y): (f32, f32), color: Color) {
        let at = Point::new(x.round(), y.round());
        if self.zoom < GREEK_BELOW {
            let width = (text.width() as f32 * self.size.0).round();
            let height = (self.size.1 * 0.4).round().max(1.0);
            let top = at.y + ((self.size.1 - height) / 2.0).round();
            let color = color.mix(self.canvas.colors.bg, 0.4);
            fill(&mut self.out.over, at.x, top, width, height, color);
            return;
        }
        let label = Label {
            text,
            face: Face::mono(false),
            size: (self.metrics.font_size * self.zoom * 2.0).round() / 2.0,
            line_height: self.size.1,
            shaping: Shaping::Advanced,
            align: Align::Left,
            middle: false,
            color: rgba(color),
            on_row: false,
        };
        self.text.write(&mut self.out.over, &label, at);
    }
}

/// How a run's status of a node reads: the shared status dot's glyph, as
/// the terminal draws it, its word and its color.
const fn status_look(status: RunStatus, colors: Colors) -> (&'static str, &'static str, Color) {
    let color = match status {
        RunStatus::Pending => colors.pending,
        RunStatus::Running | RunStatus::Ok => colors.success,
        RunStatus::Failed => colors.error,
        RunStatus::Cancelled => colors.muted,
    };
    (status.dot().glyph(), status.label(), color)
}

#[cfg(test)]
#[path = "workflow_tests.rs"]
mod tests;
