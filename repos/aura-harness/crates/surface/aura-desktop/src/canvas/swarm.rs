//! The SWARM tab's canvas as the window draws it, over the cells the
//! terminal UI left blank for it (`App::swarm_canvas`): the channel's
//! swarm as framed objects, a level a row of them, from the archived
//! agents at the bottom to main on top, with right-angled edges from
//! each object up to its parent. Drawn with the shared canvas pen, so it
//! pans and zooms as the GRAPH tab does.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use super::pen::{clip_into, fit, CanvasPen, Placement};
use super::Colors;
use crate::geom::{Color, Point};
use crate::grid::Metrics;
use crate::scene::Layers;
use crate::text::{Align, TextSystem};
use aura_ui_terminal::swarm::layout::{PlacedObject, GAP_Y};
use aura_ui_terminal::swarm::model::{Standing, SwarmObject};
use aura_ui_terminal::swarm::SwarmState;
use ratatui::layout::Rect;

/// The SWARM tab's canvas, as its UI last rendered it.
pub struct SwarmCanvas<'a> {
    pub swarm: &'a SwarmState,
    /// The grid cells it is in
    pub area: Rect,
    /// The parts of `area` it is drawn in
    pub clip: &'a [Rect],
    pub colors: Colors,
}

impl SwarmCanvas<'_> {
    /// The canvas's quads, the grid's top-left corner at `origin`.
    pub fn quads(&self, text: &mut TextSystem, metrics: Metrics, origin: Point, out: &mut Layers) {
        let viewport = self.swarm.viewport();
        let mut drawn = Layers::default();
        let at = Placement {
            area: self.area,
            origin,
            pan: viewport.pan(),
            zoom: viewport.zoom(),
            bg: self.colors.bg,
        };
        let mut pen = CanvasPen::new(text, metrics, &mut drawn, at);
        self.draw(&mut pen);
        clip_into(&drawn, self.clip, (metrics, origin), out);
    }

    fn draw(&self, pen: &mut CanvasPen<'_>) {
        let layout = self.swarm.layout();
        let model = self.swarm.model();
        for (child, parent) in layout.edges() {
            let standing = model.objects[child].standing;
            self.edge(
                pen,
                (&layout.objects[child], &layout.objects[parent]),
                standing,
            );
        }
        for (placed, object) in layout.objects.iter().zip(&model.objects) {
            if self.on_screen(pen, placed) {
                self.object(pen, placed, object);
            }
        }
        self.labels(pen);
    }

    /// Whether any of `placed` is on screen.
    fn on_screen(&self, pen: &CanvasPen<'_>, placed: &PlacedObject) -> bool {
        let (xs, ys) = pen.shown();
        let rect = placed.rect;
        usize::from(rect.right()) >= xs.start
            && usize::from(rect.x) <= xs.end
            && usize::from(rect.bottom()) >= ys.start
            && usize::from(rect.y) <= ys.end
    }

    /// Each level's name, at the left of its row of objects, kept on
    /// screen while the level is.
    fn labels(&self, pen: &mut CanvasPen<'_>) {
        let x = (pen.pan.0 + 1.0).max(2.0);
        for level in &self.swarm.layout().levels {
            let y = f32::from(level.y) + 1.0;
            pen.write(
                level.level.label(),
                (x, y),
                self.colors.secondary,
                Align::Left,
            );
        }
    }

    /// An edge from the middle of `child`'s top up to the middle of
    /// `parent`'s bottom, squared off halfway between the two levels.
    fn edge(
        &self,
        pen: &mut CanvasPen<'_>,
        (child, parent): (&PlacedObject, &PlacedObject),
        standing: Standing,
    ) {
        let color = match standing {
            Standing::Busy => self.colors.muted,
            Standing::Failing => self.colors.error,
            Standing::Idle | Standing::Gone => self.colors.faint,
        };
        let middle = |rect: aura_ui_terminal::canvas::CanvasRect| {
            f32::from(rect.x) + f32::from(rect.width) / 2.0
        };
        let width = pen.line();
        let (from, to) = (
            pen.x(middle(child.rect)).round(),
            pen.x(middle(parent.rect)).round(),
        );
        let top = pen.y(f32::from(parent.rect.bottom()) - 0.5).round();
        let turn = pen
            .y(f32::from(parent.rect.bottom()) + f32::from(GAP_Y) / 2.0)
            .round();
        let bottom = pen.y(f32::from(child.rect.y)).round();
        pen.rise(to, top, turn, width, color);
        pen.run(from.min(to), from.max(to), turn, width, color);
        pen.rise(from, turn, bottom, width, color);
    }

    /// An object: its frame, colored by how it stands, its dot and title
    /// on the first row and what it does on the second.
    fn object(&self, pen: &mut CanvasPen<'_>, placed: &PlacedObject, object: &SwarmObject) {
        let colors = self.colors;
        let rect = placed.rect;
        let (dot, border) = look(object.standing, colors);
        let left = pen.x(f32::from(rect.x) + 0.5).round();
        let right = pen.x(f32::from(rect.right()) - 0.5).round();
        let top = pen.y(f32::from(rect.y)).round();
        let bottom = pen.y(f32::from(rect.bottom()) - 0.5).round();
        let edge = pen.line();
        pen.frame((left, right), (top, bottom), edge, (colors.bg, border));
        let x = f32::from(rect.x) + 2.0;
        let y = f32::from(rect.y) + 1.0;
        let room = usize::from(rect.width.saturating_sub(6));
        pen.write(dot.0, (x, y), dot.1, Align::Left);
        pen.write(
            &fit(&object.title, room),
            (x + 2.0, y),
            colors.fg,
            Align::Left,
        );
        let room = usize::from(rect.width.saturating_sub(4));
        pen.write(
            &fit(&object.subtitle, room),
            (x, y + 1.0),
            colors.muted,
            Align::Left,
        );
    }
}

/// An object's dot, its color, and its border's color.
const fn look(standing: Standing, colors: Colors) -> ((&'static str, Color), Color) {
    match standing {
        Standing::Idle => (("●", colors.success), colors.muted),
        Standing::Busy => (("◐", colors.success), colors.primary),
        Standing::Failing => (("●", colors.error), colors.error),
        Standing::Gone => (("○", colors.muted), colors.faint),
    }
}
