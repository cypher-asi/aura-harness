//! The canvas the front end draws in the tab in front: the GRAPH tab's
//! flow. A front end that draws canvases itself ([`App::set_host_canvas`])
//! pans, zooms, clicks and hovers through these calls and never asks
//! which tab is in front.
//!
//! At most one canvas is hosted at a time, as only one chat tab is drawn.
//!
//! SWARM's graph is drawn on the grid, never hosted, but the front end
//! works it with the same pointer: [`App::pointer_canvas`] is the hosted
//! canvas, else the graph, and panning and clicking go to whichever it
//! is. Zoom and hover stay the hosted canvas's; the graph's hover comes
//! from the grid's moves.

use super::App;
use ratatui::layout::Rect;

/// Where the hosted canvas in front is, and how it is looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostedCanvas<'a> {
    /// The screen cells it is in; its top left cell shows canvas cell
    /// `pan`
    pub area: Rect,
    /// The parts of `area` to draw it in: those no overlay, menu or
    /// selection was drawn over
    pub clip: &'a [Rect],
    pub pan: (f32, f32),
    /// Screen cells to a canvas cell
    pub zoom: f32,
}

impl App {
    /// The canvas the front end draws this frame, when one is on screen.
    #[must_use]
    pub fn hosted_canvas(&self) -> Option<HostedCanvas<'_>> {
        let viewport = self.flow.viewport();
        Some(HostedCanvas {
            area: viewport.hosted_area()?,
            clip: viewport.clip(),
            pan: viewport.pan(),
            zoom: viewport.zoom(),
        })
    }

    /// The canvas the front end's pointer works this frame: the hosted
    /// canvas, else SWARM's graph at zoom 1, panned by whole cells as it
    /// is drawn, within the cells nothing covers.
    #[must_use]
    pub fn pointer_canvas(&self) -> Option<HostedCanvas<'_>> {
        if let Some(hosted) = self.hosted_canvas() {
            return Some(hosted);
        }
        let graph = self.swarm_graph_shown()?;
        Some(HostedCanvas {
            area: graph.area()?,
            clip: graph.clip(),
            pan: graph.pan(),
            zoom: 1.0,
        })
    }

    /// Move the view of [`Self::pointer_canvas`] `dx` × `dy` canvas
    /// cells.
    pub fn pan_canvas(&mut self, dx: f32, dy: f32) {
        if self.canvas_in_front() {
            self.pan_flow(dx, dy);
        } else if self.swarm_graph_shown().is_some() && self.swarm_graph_mut().pan_by(dx, dy) {
            self.ticks.redraw = true;
        }
    }

    /// Zoom the hosted canvas by `factor` around `anchor`, in screen cells
    /// from the top left of its area (its middle for `None`).
    pub fn zoom_canvas(&mut self, factor: f32, anchor: Option<(f32, f32)>) {
        if self.canvas_in_front() {
            self.zoom_flow(factor, anchor);
        }
    }

    /// A click at canvas point `(x, y)` of [`Self::pointer_canvas`], in
    /// canvas cells. Returns whether it was on something the canvas
    /// shows: on the graph, a slot, which it works as a click on it does.
    pub fn click_canvas_at(&mut self, x: f32, y: f32) -> bool {
        if self.canvas_in_front() {
            return self.click_flow_at(x, y);
        }
        let Some(slot) = (self.swarm_graph_shown()).and_then(|graph| graph.slot_at_point(x, y))
        else {
            return false;
        };
        self.open_swarm_slot(slot);
        self.ticks.redraw = true;
        true
    }

    /// The pointer is at canvas point `at` of the hosted canvas, or off
    /// it for `None`. Returns whether something under it is to be drawn
    /// differently.
    pub fn hover_canvas_at(&mut self, at: Option<(f32, f32)>) -> bool {
        let at = at.filter(|_| self.canvas_in_front());
        self.hover_flow_at(at)
    }

    /// Whether the flow's canvas is hosted on screen.
    fn canvas_in_front(&self) -> bool {
        self.flow.viewport().hosted_area().is_some()
    }
}
