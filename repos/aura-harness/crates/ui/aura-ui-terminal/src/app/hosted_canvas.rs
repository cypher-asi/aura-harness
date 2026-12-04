//! The canvas the front end draws in the tab in front, whichever tab it
//! is: the GRAPH tab's flow, or the SWARM tab's swarm. A front end that
//! draws canvases itself ([`App::set_host_canvas`]) pans, zooms, clicks
//! and hovers through these calls and never asks which tab is in front.
//!
//! At most one canvas is hosted at a time, as only one chat tab is drawn.

use super::App;
use crate::canvas::viewport::Viewport;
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

/// Which tab's canvas is hosted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Front {
    Flow,
    Swarm,
}

impl App {
    /// The canvas the front end draws this frame, when one is on screen.
    #[must_use]
    pub fn hosted_canvas(&self) -> Option<HostedCanvas<'_>> {
        let viewport = self.front_viewport()?.1;
        Some(HostedCanvas {
            area: viewport.hosted_area()?,
            clip: viewport.clip(),
            pan: viewport.pan(),
            zoom: viewport.zoom(),
        })
    }

    /// Move the hosted canvas's view `dx` × `dy` canvas cells.
    pub fn pan_canvas(&mut self, dx: f32, dy: f32) {
        match self.front() {
            Some(Front::Flow) => self.pan_flow(dx, dy),
            Some(Front::Swarm) => self.swarm.pan_by(dx, dy),
            None => {}
        }
    }

    /// Zoom the hosted canvas by `factor` around `anchor`, in screen cells
    /// from the top left of its area (its middle for `None`).
    pub fn zoom_canvas(&mut self, factor: f32, anchor: Option<(f32, f32)>) {
        match self.front() {
            Some(Front::Flow) => self.zoom_flow(factor, anchor),
            Some(Front::Swarm) => self.swarm.zoom_at(factor, anchor),
            None => {}
        }
    }

    /// A click at canvas point `(x, y)` of the hosted canvas, in canvas
    /// cells. Returns whether it was on something the canvas shows.
    pub fn click_canvas_at(&mut self, x: f32, y: f32) -> bool {
        match self.front() {
            Some(Front::Flow) => self.click_flow_at(x, y),
            Some(Front::Swarm) => self.swarm.layout().object_at(x, y).is_some(),
            None => false,
        }
    }

    /// The pointer is at canvas point `at` of the hosted canvas, or off
    /// it for `None`. Returns whether something under it is to be drawn
    /// differently.
    pub fn hover_canvas_at(&mut self, at: Option<(f32, f32)>) -> bool {
        match (self.front(), at) {
            (Some(Front::Flow), at) => self.hover_flow_at(at),
            // Off the graph: whatever it lit goes out.
            (Some(Front::Swarm) | None, _) => self.hover_flow_at(None),
        }
    }

    fn front(&self) -> Option<Front> {
        self.front_viewport().map(|(front, _)| front)
    }

    /// The hosted canvas on screen and its viewport.
    fn front_viewport(&self) -> Option<(Front, &Viewport)> {
        let flow = self.flow.viewport();
        let swarm = self.swarm.viewport();
        if flow.hosted_area().is_some() {
            Some((Front::Flow, flow))
        } else {
            swarm.hosted_area().map(|_| (Front::Swarm, swarm))
        }
    }
}
