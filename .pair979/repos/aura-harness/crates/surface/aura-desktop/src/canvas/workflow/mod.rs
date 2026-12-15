//! An open workflow's canvas as the window draws it, in place of the box
//! characters the terminal draws it with: the same nodes on the same grid
//! of canvas cells and the same right-angled routes between them, but
//! zoomed by any amount (`View::zoom`), panned by any fraction of a cell,
//! and a node being dragged follows the pointer pixel by pixel until it
//! drops onto a whole cell. It is drawn only where the terminal UI left
//! the canvas blank (`HostedWorkflow::clip`), so menus and the run bar
//! stay over it.
//!
//! Every node is a card with a border of one line (`line_width`, a pixel
//! at the default font) in the design system's card colors, the accent
//! when selected (`node.rs`). Every mark on it is a kit icon
//! ([`aura_ui::icon::Icon`]) stamped like the grid's: the node's own, its
//! placement, its run status, its pins, and each wire's head.
//!
//! A wire being drawn from an out-pin goes, in the accent, to the
//! pointer's cell, and snaps to the route into the node it may end on,
//! whose border and in-pin light. An edge the pointer would take is drawn
//! in the text's color; one picked up by its end is drawn as that wire.
//!
//! A node being dragged is drawn where the editor holds it, by fractions
//! of a cell as the pointer moves by the pixel, over the other cards; its
//! edges are routed to it there on every move (`Editor::edge_corners`),
//! and the lines it snapped to are drawn in the accent (`guides.rs`).
//!
//! Only what is on screen is drawn, found through the canvas's index.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

mod guides;
mod node;

use super::{clipped, Colors, GREEK_BELOW};
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::Metrics;
use crate::scene::Layers;
use crate::shapes::icon::cell_size;
use crate::text::{Align, Face, Label, Shaping, TextSystem};
use crate::zui_paint::{self, cells, solid, Canvas, NoImages};
use aura_ui::icon::Icon;
use aura_ui::zui_look::icon_key;
use aura_ui_terminal::canvas::route::corners;
use aura_ui_terminal::canvas::{CanvasRect, Gesture, Selected};
use aura_ui_terminal::HostedWorkflow;
use unicode_width::UnicodeWidthStr;

/// The open workflow's canvas, as its UI last rendered it.
pub struct WorkflowCanvas<'a> {
    pub hosted: HostedWorkflow<'a>,
    pub colors: Colors,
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

    /// Width of lines, in whole pixels: the window's line at its font,
    /// whatever the zoom.
    fn line(&self) -> f32 {
        crate::shapes::icon::line_width(&self.metrics)
    }

    fn draw(&mut self) {
        let editor = self.canvas.hosted.editor;
        let index = editor.index();
        let visible = editor.view.visible();
        let rewired = match editor.gesture() {
            Some(&Gesture::Connect { rewires, .. }) => rewires,
            _ => None,
        };
        for edge in index.edges_in(visible) {
            // An edge picked up by its end is drawn as the loose wire.
            if rewired != Some(edge) {
                self.edge(edge);
            }
        }
        self.guides();
        if let Some(&Gesture::Connect {
            from, to, target, ..
        }) = editor.gesture()
        {
            self.loose_edge(from, to, target);
        }
        // The node being moved is drawn where it is held, over the others.
        let held = match editor.gesture() {
            Some(&Gesture::Move { index, .. }) => Some(index),
            _ => None,
        };
        let nodes = index.nodes_in(visible);
        for &node in nodes.iter().filter(|&&n| Some(n) != held) {
            self.node(node);
        }
        if let Some(node) = held.filter(|n| nodes.contains(n)) {
            self.node(node);
        }
    }

    /// Edge `edge` along its route, ending in its head at its target: the
    /// accent when selected, the text's color when a press would take
    /// it, else muted.
    fn edge(&mut self, edge: usize) {
        let editor = self.canvas.hosted.editor;
        let Some(corners) = editor.edge_corners(edge) else {
            return;
        };
        let colors = self.canvas.colors;
        let color = if editor.selected() == Some(Selected::Edge(edge)) {
            colors.primary
        } else if editor.hovered_edge() == Some(edge) {
            colors.fg
        } else {
            colors.muted
        };
        self.wire(&corners, color, true);
    }

    /// The edge being drawn from node `from`'s out-pin: into node
    /// `target`'s in-pin when it may end there, else to canvas cell `to`.
    fn loose_edge(&mut self, from: usize, to: (u16, u16), target: Option<usize>) {
        let index = self.canvas.hosted.editor.index();
        let Some(rect) = index.rect(from) else {
            return;
        };
        let snapped = target.and_then(|t| index.rect(t));
        // A one-cell target whose left border is the pointer's cell.
        let loose = CanvasRect {
            x: to.0.saturating_add(1),
            y: to.1,
            width: 1,
            height: 1,
        };
        let corners = corners(rect.into(), snapped.unwrap_or(loose).into());
        let color = self.canvas.colors.primary;
        self.wire(&corners, color, snapped.is_some());
    }

    /// A wire through the cells of `corners`, canvas cells that may be
    /// fractions, in `color`, with its head when `headed`.
    fn wire(&mut self, corners: &[(f32, f32)], color: Color, headed: bool) {
        let points: Vec<(f32, f32)> = corners
            .iter()
            .map(|&(x, y)| (self.x(x + 0.5), self.y(y + 0.5)))
            .collect();
        self.path(&points, color);
        if let (true, Some(&end)) = (headed, corners.last()) {
            self.head(end, color);
        }
    }

    /// Straight stretches between `points`, across or down.
    fn path(&mut self, points: &[(f32, f32)], color: Color) {
        let width = self.line();
        let half = (width / 2.0).floor();
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let (left, right) = (x0.min(x1).round(), x0.max(x1).round());
            let (top, bottom) = (y0.min(y1).round(), y0.max(y1).round());
            solid(
                &mut self.out.under,
                (
                    left - half,
                    top - half,
                    right - left + width,
                    bottom - top + width,
                ),
                color,
                0.0,
            );
        }
    }

    /// A wire's head ([`Icon::WireEnd`]) in canvas cell `(x, y)`, the
    /// cell before its target's left border, its tip on the border.
    fn head(&mut self, (x, y): (f32, f32), color: Color) {
        let size = self.icon_size();
        // Carbon's caret points right from 12 to 22 of its 32 units.
        let tip = self.x(x + 1.0);
        let middle = self.y(y + 0.5);
        let centre = Point::new(tip - size * 6.0 / 32.0, middle);
        self.icon_at(Icon::WireEnd, centre, size, color);
    }

    /// The size an icon is stamped at on a row of the canvas: the grid's
    /// icon at this zoom.
    fn icon_size(&self) -> f32 {
        cell_size(Rectangle::new(
            Point::new(0.0, 0.0),
            Size::new(self.size.0, self.size.1),
        ))
    }

    /// Stamp `icon`, `size` pixels square, centred on `centre`.
    fn icon_at(&mut self, icon: Icon, centre: Point, size: f32, color: Color) {
        let rect = Rectangle::new(
            Point::new(centre.x - size / 2.0, centre.y - size / 2.0),
            Size::new(size, size),
        );
        let [r, g, b, a] = rgba(color);
        let item = zui::paint::Item::Icon {
            rect: zui::Rect::new(rect.x, rect.y, size, size),
            name: icon_key(icon),
            color: zui::Color::rgba(r, g, b, a),
        };
        let canvas = &mut Canvas {
            text: &mut *self.text,
            images: &mut NoImages,
            line: 1.0,
        };
        zui_paint::shapes(&[item], canvas, &mut self.out.over);
    }

    /// `icon` across the two cells from pixel `(x, y)`, their top left,
    /// as the grid sets a row's icon.
    fn row_icon(&mut self, icon: Icon, (x, y): (f32, f32), color: Color) {
        let centre = Point::new(x + self.size.0, y + self.size.1 / 2.0);
        let size = self.icon_size();
        self.icon_at(icon, centre, size, color);
    }

    /// `text` with its top left at pixel `(x, y)`; a bar when zoomed out.
    fn write(&mut self, text: &str, (x, y): (f32, f32), color: Color) {
        let at = Point::new(x.round(), y.round());
        if self.zoom < GREEK_BELOW {
            let width = (text.width() as f32 * self.size.0).round();
            let height = (self.size.1 * 0.4).round().max(1.0);
            let top = at.y + ((self.size.1 - height) / 2.0).round();
            let color = color.mix(self.canvas.colors.card_fill, 0.4);
            solid(&mut self.out.over, (at.x, top, width, height), color, 0.0);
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
        cells::write(self.text, &mut self.out.over, (&label, at), None);
    }
}

#[cfg(test)]
mod tests;
