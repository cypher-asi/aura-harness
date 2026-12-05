//! The GRAPH tab's canvas as the window draws it, in place of the box
//! characters the terminal draws it with (`App::set_host_canvas`): the
//! same cards on the same grid of cells, with right-angled wires between them,
//! panned by any fraction of a cell and zoomed (`FlowState::zoom`). It is
//! drawn only where the terminal UI left the canvas blank
//! (`App::flow_canvas_clip`), so menus and overlays stay over it.
//!
//! Only what is on screen is drawn, found through the layout's indexes.
//! Text is set at sizes snapped to half a pixel and the shapes are few, so
//! zooming does not fill the atlas; zoomed far out, text is a bar.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

mod card;
pub(crate) mod pen;
pub mod workflow;

use crate::geom::{Color, Point};
use crate::grid::{self, Metrics, Palette};
use crate::scene::Layers;
use crate::text::{Align, TextSystem};
use aura_ui::events::TraceNodeStatus;
use aura_ui_terminal::flow_layout::{FlowLayout, Wire, WireKind, CARD_WIDTH};
use aura_ui_terminal::FlowState;
pub(crate) use pen::clipped;
use pen::{clip_into, fit, CanvasPen, Placement, GREEK_BELOW};
use ratatui::layout::Rect;
use std::ops::{Deref, DerefMut, Range};
use unicode_width::UnicodeWidthStr;

/// The theme's colors the canvas is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub(crate) fg: Color,
    pub(crate) bg: Color,
    pub(crate) text: Color,
    pub(crate) muted: Color,
    pub(crate) faint: Color,
    pub(crate) primary: Color,
    pub(crate) secondary: Color,
    pub(crate) success: Color,
    pub(crate) warning: Color,
    pub(crate) error: Color,
    pub(crate) pending: Color,
    pub(crate) selection: Color,
    pub(crate) on_selection: Color,
    /// A card's inside and its border, the design system's
    /// (`design::card_fill`, `design::card_border`)
    pub(crate) card_fill: Color,
    pub(crate) card_border: Color,
}

impl Colors {
    pub fn new(theme: &aura_ui_terminal::Theme, palette: Palette) -> Self {
        let c = &theme.colors;
        let color = |color| grid::color(color, palette.fg);
        Self {
            fg: color(c.foreground),
            bg: palette.bg,
            text: palette.text,
            muted: palette.muted,
            faint: palette.faint,
            primary: palette.accent,
            secondary: color(c.secondary),
            success: color(c.success),
            warning: color(c.warning),
            error: color(c.error),
            pending: color(c.pending),
            selection: color(c.selection),
            on_selection: grid::color(c.on_selection, palette.bg),
            card_fill: grid::color(aura_ui_terminal::design::card_fill(theme), palette.bg),
            card_border: color(aura_ui_terminal::design::card_border(theme)),
        }
    }
}

/// The canvas of the chat tab in front, when the window draws one: the
/// GRAPH tab's flow.
pub enum TabCanvas<'a> {
    Flow(Canvas<'a>),
}

impl TabCanvas<'_> {
    /// The canvas's quads, the grid's top-left corner at `origin`.
    pub fn quads(&self, text: &mut TextSystem, metrics: Metrics, origin: Point, out: &mut Layers) {
        match self {
            Self::Flow(canvas) => canvas.quads(text, metrics, origin, out),
        }
    }
}

/// The canvas of the tab in front, as its UI last rendered it.
pub struct Canvas<'a> {
    pub flow: &'a FlowState,
    /// The grid cells it is in
    pub area: Rect,
    /// The parts of `area` it is drawn in
    pub clip: &'a [Rect],
    pub colors: Colors,
}

impl Canvas<'_> {
    /// The canvas's quads, the grid's top-left corner at `origin`.
    pub fn quads(&self, text: &mut TextSystem, metrics: Metrics, origin: Point, out: &mut Layers) {
        let mut drawn = Layers::default();
        let at = Placement {
            area: self.area,
            origin,
            pan: self.flow.pan(),
            zoom: self.flow.zoom(),
            bg: self.colors.bg,
        };
        Pen {
            canvas: self,
            layout: self.flow.layout(),
            pen: CanvasPen::new(text, metrics, &mut drawn, at),
        }
        .draw();
        clip_into(&drawn, self.clip, (metrics, origin), out);
    }
}

/// The graph's pen: the shared canvas pen, and what it draws.
struct Pen<'a, 'b> {
    canvas: &'a Canvas<'a>,
    layout: &'a FlowLayout,
    pen: CanvasPen<'b>,
}

impl<'b> Deref for Pen<'_, 'b> {
    type Target = CanvasPen<'b>;

    fn deref(&self) -> &Self::Target {
        &self.pen
    }
}

impl DerefMut for Pen<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.pen
    }
}

impl Pen<'_, '_> {
    fn colors(&self) -> Colors {
        self.canvas.colors
    }

    fn draw(&mut self) {
        let (xs, ys) = self.shown();
        self.names(&xs);
        let selected = self.canvas.flow.selected_card();
        let mut wires: Vec<(bool, Wire)> = self
            .layout
            .visible_wires(&xs, &ys)
            .into_iter()
            .map(|at| {
                let wire = self.layout.wires[at];
                (
                    Some(wire.from) == selected || Some(wire.to) == selected,
                    wire,
                )
            })
            .collect();
        wires.sort_by_key(|(hot, _)| *hot);
        for (hot, wire) in &wires {
            if self.layout.stacked(wire) {
                self.spine(*wire, *hot);
            } else {
                self.wire(*wire, *hot);
            }
        }
        let linked = self.canvas.flow.linked_cards();
        for card in self.layout.visible_cards(&xs, &ys) {
            self.card(card, selected, &linked);
        }
    }

    /// Each agent's name above its turns, kept on screen while any of
    /// them is, after the marker that folds it. The agent on screen goes
    /// unnamed; its name is the chat's.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn names(&mut self, xs: &Range<usize>) {
        let flow = self.canvas.flow;
        let color = self.colors().secondary;
        for span in self.layout.spans.iter().filter(|span| span.lane != 0) {
            let start = FlowLayout::column_x(span.first);
            let end = FlowLayout::column_x(span.last) + CARD_WIDTH;
            if end < xs.start || start > xs.end {
                continue;
            }
            let y = self.layout.bands[span.band].y as f32;
            let name = fit(
                &flow.lanes()[span.lane].name,
                (end - start).saturating_sub(2),
            );
            let width = name.width() as f32 + 2.0;
            let (start, end) = (start as f32, end as f32);
            let x = (self.pan.0 + 1.0).clamp(start, (end - width).max(start));
            self.fold_marker(flow.lane_is_folded(span.lane), (x, y), color);
            self.write(&name, (x + 2.0, y), color, Align::Left);
        }
    }

    /// A wire's color: the selection's when it joins the selected card;
    /// for a wire giving an agent its work, how the work went once it
    /// came back; else its kind's, a gray a step up from the one before:
    /// the flow in `faint`, spawns and links in `muted`, messages in the
    /// content gray, and returns in the accent.
    fn wire_color(&self, wire: &Wire, hot: bool) -> Color {
        let colors = self.colors();
        if hot {
            return colors.primary;
        }
        match self.canvas.flow.wire_status(wire) {
            Some(TraceNodeStatus::Ok) => return colors.success,
            Some(TraceNodeStatus::Error) => return colors.error,
            _ => {}
        }
        match wire.kind {
            WireKind::Next | WireKind::Spine => colors.faint,
            WireKind::Spawn | WireKind::Link => colors.muted,
            WireKind::Message => colors.text,
            WireKind::Return => colors.success,
        }
    }

    /// The pixel column a wire down canvas column `x` is drawn from.
    fn column_px(&self, x: usize) -> f32 {
        self.x(x as f32 + 0.5).round()
    }

    /// The pixel row a wire along canvas row `y` is drawn from.
    fn row_px(&self, y: usize) -> f32 {
        self.y(y as f32 + 0.5).round()
    }

    /// One wire: out of its port, along its row to the gutter before the
    /// block it goes to, square up or down there onto its card's row,
    /// and into its side (over the block's spine, for a subcard).
    fn wire(&mut self, wire: Wire, hot: bool) {
        let (from_x, from_y) = self.layout.port_out(wire.from, wire.row);
        let (to_x, to_y) = self.layout.port_in(wire.to);
        let gutter = FlowLayout::column_x(self.layout.cards[wire.to].column);
        if gutter < from_x + 3 {
            return;
        }
        let color = self.wire_color(&wire, hot);
        let width = self.line();
        let (start, end) = (self.column_px(from_x), self.column_px(to_x));
        let (sy, ey) = (self.row_px(from_y), self.row_px(to_y));
        if from_y == to_y {
            self.run(start, end, sy, width, color);
            return;
        }
        let turn = self
            .x(gutter as f32 - 1.5 - wire.track as f32 * 0.5)
            .round()
            .max(start);
        self.run(start, turn, sy, width, color);
        self.rise(turn, sy.min(ey), sy.max(ey), width, color);
        self.run(turn, end, ey, width, color);
    }

    /// A spine wire: down from the main card's bottom edge, then across
    /// into the subcard's side. The wires of one block share the spine.
    fn spine(&mut self, wire: Wire, hot: bool) {
        let main = self.layout.card_rect(wire.from);
        let (to_x, to_y) = self.layout.port_in(wire.to);
        let color = self.wire_color(&wire, hot);
        let width = self.line();
        let x = self.column_px(self.layout.spine_x(wire.from));
        let (top, ey) = (self.card_bottom(main), self.row_px(to_y));
        self.rise(x, top, ey, width, color);
        let end = self.column_px(to_x);
        self.run(x, end, ey, width, color);
    }
}

#[cfg(test)]
mod tests;
