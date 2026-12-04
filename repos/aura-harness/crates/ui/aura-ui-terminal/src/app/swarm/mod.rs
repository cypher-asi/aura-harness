//! The chat panel's SWARM tab, for an open channel: the channel's swarm
//! as a tree on a canvas, from the bottom up its archived agents, its
//! active agents, the merge runner, and main, with edges where work goes
//! from one level to the next.
//!
//! Nothing new is asked of the session: the swarm is built from what the
//! app already keeps of the open channel, live (its members, its merge
//! queue, the project's tasks), each time the tab is drawn
//! ([`App::refresh_swarm`]). [`model`] works out the objects and
//! [`layout`] places them; the view is the shared canvas's
//! ([`Viewport`]). A front end that draws canvases itself
//! ([`App::set_host_canvas`]) draws it from [`App::swarm`] and reaches it
//! through [`App::hosted_canvas`]; a terminal shows it as text
//! (`renderer::swarm`).

pub mod layout;
pub mod model;
pub mod motion;
pub mod open;
pub mod slots;

use super::App;
use crate::canvas::viewport::{CanvasView, Viewport};
use layout::{object_rows, SwarmLayout};
use model::{SwarmModel, SwarmSources};
use motion::SlotMotion;
use ratatui::layout::Rect;
use slots::SlotKey;
use std::time::Instant;

/// The SWARM tab: whether it is open, its view, and the swarm as last
/// drawn.
#[derive(Debug, Default)]
pub struct SwarmState {
    /// Whether SWARM is the chat panel's open tab
    open: bool,
    viewport: Viewport,
    model: SwarmModel,
    layout: SwarmLayout,
    /// Whether the view was put on the swarm since the tab opened
    placed: bool,
    /// The slots on their way from one object to another
    motion: SlotMotion,
}

impl SwarmState {
    /// Whether SWARM is the chat panel's open tab.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Open or close the tab; opened, the view goes back over the swarm.
    pub(crate) fn set_open(&mut self, open: bool) {
        if open && !self.open {
            self.placed = false;
            self.motion.reset();
        }
        self.open = open;
        if !open {
            self.viewport.end_drag();
        }
    }

    /// The swarm as last built.
    #[must_use]
    pub const fn model(&self) -> &SwarmModel {
        &self.model
    }

    /// Where its objects are on the canvas.
    #[must_use]
    pub const fn layout(&self) -> &SwarmLayout {
        &self.layout
    }

    /// The pan, the zoom and where the canvas was drawn.
    #[must_use]
    pub const fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    /// Replace the swarm with `model`, placed afresh at `now`: a slot
    /// whose work moved to another object starts on its way there.
    pub(crate) fn rebuild(&mut self, model: SwarmModel, now: Instant) {
        self.layout = SwarmLayout::build(&model, &object_rows);
        self.motion.update(&model, &self.layout, now);
        self.model = model;
    }

    /// Where slot `key` is drawn at `now`, in canvas cells: where it is
    /// laid out, or on its way there.
    #[must_use]
    pub fn slot_place(&self, key: &SlotKey, now: Instant) -> Option<(f32, f32)> {
        self.motion.slot_place(key, &self.layout, now)
    }

    /// Whether a slot is on its way at `now`.
    #[must_use]
    pub fn animating(&self, now: Instant) -> bool {
        self.motion.animating(now)
    }

    /// Remember where the canvas is drawn this frame, `area` on screen,
    /// and whether the front end draws it. The first time after the tab
    /// opens, the view is put over the swarm: its top, and its middle
    /// across.
    pub(crate) fn set_view(&mut self, area: Option<Rect>, hosted: bool) {
        let Some(area) = area else {
            self.viewport.set_view(None, false);
            return;
        };
        if !self.placed {
            self.place(area);
        }
        let pan = self.viewport.pan();
        self.viewport
            .set_view(Some(CanvasView { area, pan }), hosted);
    }

    /// Put the view over the swarm in a view of `area`'s size.
    fn place(&mut self, area: Rect) {
        let zoom = self.viewport.zoom();
        let width = f32::from(area.width) / zoom;
        let across = (f32::from(self.layout.width) - width) / 2.0;
        self.viewport.set_pan((across, 0.0));
        self.placed = true;
    }

    /// Once the frame is drawn: which cells of a hosted canvas nothing
    /// was drawn over.
    pub(crate) fn take_marks(&mut self, buffer: &mut ratatui::buffer::Buffer) {
        self.viewport.take_marks(buffer);
    }

    /// Move the view `dx` × `dy` canvas cells.
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.viewport.pan_by(dx, dy);
    }

    /// Zoom by `factor` around `anchor`, in screen cells from the view's
    /// top left (its middle for `None`).
    pub fn zoom_at(&mut self, factor: f32, anchor: Option<(f32, f32)>) {
        self.viewport.zoom_at(factor, anchor);
    }
}

impl App {
    /// The SWARM tab.
    #[must_use]
    pub const fn swarm(&self) -> &SwarmState {
        &self.swarm
    }

    pub(crate) fn swarm_mut(&mut self) -> &mut SwarmState {
        &mut self.swarm
    }

    /// Build the open channel's swarm again from what the app holds of it
    /// now; with no channel open, it is empty.
    pub(crate) fn refresh_swarm(&mut self) {
        let model = match self.open_channel() {
            Some(channel) => {
                let agent_of = |label: &str| self.agent_link_target(label);
                SwarmModel::build(&SwarmSources {
                    channel,
                    queue: self.open_channel_queue(),
                    tasks: self.task_list.tasks(),
                    agent_of: &agent_of,
                })
            }
            None => SwarmModel::default(),
        };
        let now = self.frame_now();
        self.swarm.rebuild(model, now);
    }

    /// Whether the SWARM tab is on screen with a slot on its way, so the
    /// front end keeps drawing frames.
    #[must_use]
    pub fn swarm_animating(&self) -> bool {
        (self.swarm.is_open() && self.swarm.animating(self.frame_now()))
            || self.swarm_detail_opening()
    }

    /// The screen cells of the SWARM tab's canvas in the last frame, when
    /// the front end draws it and the tab is on screen.
    #[must_use]
    pub fn swarm_canvas(&self) -> Option<Rect> {
        self.swarm.viewport.hosted_area()
    }
}

#[cfg(test)]
pub(crate) mod tests;
