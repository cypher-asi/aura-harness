//! SWARM's graph: the open channel's machines (this computer, each cloud
//! machine), the agents in each machine's slots, and wires from the
//! machines of coordinators and leads to the machines of the members they
//! run; under them, how their work reaches the target branch: each
//! agent's branch, the leaves of the merge queue's tree of checks when it
//! has one, the queue's runner and the target, wired in that order.
//!
//! [`model`] groups the tree's agents by where they run, [`pipeline`]
//! adds the stops of the merge queue, [`layout`] puts the boxes on a
//! canvas of cells and [`route`] wires them. Both are rebuilt from what the app
//! holds each time the tab is drawn ([`App::refresh_swarm_graph`]), as
//! the list is, so the graph follows members as they start, move and
//! finish. The canvas is drawn on the grid at zoom 1 (never hosted), and
//! the wheel and a drag pan it when it overflows the panel.

pub mod layout;
pub mod model;
pub mod pipeline;
mod route;
#[cfg(test)]
pub(crate) mod tests;

use super::super::App;
use crate::canvas::viewport::{CanvasView, Viewport};
use crate::events::{MergeStateView, ProgrammedAgent};
use crate::host::PlacementView;
use layout::GraphLayout;
use model::{GraphSources, Place, RunnerSource, SlotFill, SwarmGraph};
use pipeline::PipelineSources;
use ratatui::layout::Rect;

/// The graph as last built and laid out, where it is looked at, and
/// where its slots were drawn.
#[derive(Debug, Default)]
pub struct GraphState {
    graph: SwarmGraph,
    layout: GraphLayout,
    viewport: Viewport,
    /// Each slot on screen last frame: where, and its index in the
    /// layout's slots
    drawn: Vec<(Rect, usize)>,
}

impl GraphState {
    /// The graph as last built.
    #[must_use]
    pub const fn graph(&self) -> &SwarmGraph {
        &self.graph
    }

    /// Where its machines, slots and wires go.
    #[must_use]
    pub const fn layout(&self) -> &GraphLayout {
        &self.layout
    }

    /// Replace the graph with `graph`, laid out `width` columns wide.
    pub(crate) fn rebuild(&mut self, graph: SwarmGraph, width: u16) {
        self.layout = GraphLayout::new(&graph, width);
        self.graph = graph;
        self.clamp();
    }

    /// The graph is drawn in `area` this frame: keep the view on it, and
    /// return the canvas cell at the area's top left.
    pub(crate) fn place(&mut self, area: Rect) -> (u16, u16) {
        let pan = self.viewport.pan();
        self.viewport
            .set_view(Some(CanvasView { area, pan }), false);
        self.clamp();
        let pan = self.viewport.pan();
        self.viewport
            .set_view(Some(CanvasView { area, pan }), false);
        (whole(pan.0), whole(pan.1))
    }

    /// Whether the graph is larger than where it was drawn.
    #[must_use]
    pub fn overflows(&self) -> bool {
        let (width, height) = self.layout.size;
        self.viewport
            .view()
            .is_some_and(|view| width > view.area.width || height > view.area.height)
    }

    /// Keep the view on the graph.
    fn clamp(&mut self) {
        let Some(view) = self.viewport.view() else {
            return;
        };
        let (width, height) = self.layout.size;
        let content = (f32::from(width), f32::from(height));
        let seen = (f32::from(view.area.width), f32::from(view.area.height));
        self.viewport.clamp_pan(content, seen);
    }

    /// Move the view `dx` × `dy` cells, as far as the graph goes. Returns
    /// whether it moved.
    pub(crate) fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        let before = self.viewport.pan();
        self.viewport.pan_by(dx, dy);
        self.clamp();
        self.viewport.pan() != before
    }

    /// Remember where each slot on screen was drawn, with its index in
    /// the layout's slots.
    pub(crate) fn set_drawn(&mut self, drawn: Vec<(Rect, usize)>) {
        self.drawn = drawn;
    }

    /// Forget where anything was drawn: the graph is off screen.
    pub(crate) fn forget_drawn(&mut self) {
        self.drawn.clear();
        self.viewport.set_view(None, false);
        self.viewport.end_drag();
    }

    /// The index of the slot drawn at a screen cell last frame.
    #[must_use]
    pub(crate) fn slot_at(&self, column: u16, row: u16) -> Option<usize> {
        (self.drawn.iter())
            .find(|(area, _)| area.contains((column, row).into()))
            .map(|&(_, at)| at)
    }

    /// Whether a screen cell is on the graph as last drawn.
    pub(crate) fn on_canvas(&self, column: u16, row: u16) -> bool {
        self.viewport.canvas_at(column, row).is_some()
    }

    /// What fills slot `at` of the layout.
    #[must_use]
    pub fn fill_of(&self, at: usize) -> Option<&SlotFill> {
        let &(machine, slot, _) = self.layout.slots.get(at)?;
        Some(&self.graph.machines.get(machine)?.slots.get(slot)?.fill)
    }

    pub(crate) fn start_drag(&mut self, column: u16, row: u16) {
        self.viewport.start_drag(column, row);
    }

    /// The pointer moved with the button down: pan along. Returns whether
    /// a drag is under way.
    pub(crate) fn drag_to(&mut self, column: u16, row: u16) -> bool {
        let Some((dx, dy)) = self.viewport.drag_to(column, row) else {
            return false;
        };
        self.pan_by(dx, dy);
        true
    }

    /// The button came up. Returns whether it ended a drag.
    pub(crate) fn end_drag(&mut self) -> bool {
        self.viewport.end_drag()
    }
}

/// The whole cells of a pan that is never negative once clamped.
fn whole(value: f32) -> u16 {
    // Clamped to 0..=content, which is at most u16::MAX cells.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = value.max(0.0).floor().min(f32::from(u16::MAX)) as u16;
    cells
}

impl App {
    /// SWARM's graph.
    #[must_use]
    pub(crate) const fn swarm_graph(&self) -> &GraphState {
        &self.swarm.graph
    }

    pub(crate) fn swarm_graph_mut(&mut self) -> &mut GraphState {
        &mut self.swarm.graph
    }

    /// Build the graph again from the tree as last built, where the app
    /// says each agent runs and what the channel's merge queue holds,
    /// laid out `width` columns wide.
    pub(crate) fn refresh_swarm_graph(&mut self, width: u16) {
        let place_of = |id: &str| self.swarm_place_of(id);
        let agent_of = |label: &str| self.agent_link_target(label);
        let branch_of = |id: &str| self.swarm_branch_of(id);
        let queue = (self.open_channel_queue()).filter(|queue| !queue.target.trim().is_empty());
        let graph = SwarmGraph::build(&GraphSources {
            tree: &self.swarm.tree,
            place_of: &place_of,
            runner: self.swarm_runner(),
            pipeline: queue.map(|queue| PipelineSources {
                queue,
                now: chrono::Utc::now().timestamp(),
                agent_of: &agent_of,
                branch_of: &branch_of,
            }),
        });
        self.swarm.graph.rebuild(graph, width);
    }

    /// The branch the open channel's member `id` has checked out, as the
    /// channels list says.
    fn swarm_branch_of(&self, id: &str) -> Option<String> {
        let members = &self.open_channel()?.members;
        let member = members.iter().find(|member| member.id == id)?;
        member.workspace.as_ref()?.branch.clone()
    }

    /// Whether the open channel's queue has an entry under test: the
    /// graph is drawn again while it does, so its percent moves.
    pub(crate) fn swarm_graph_testing(&self) -> bool {
        self.open_channel_queue()
            .is_some_and(|queue| !queue.running().is_empty())
    }

    /// Where the agent with hex id `id` runs: an agent the app placed
    /// nowhere runs here.
    fn swarm_place_of(&self, id: &str) -> Place {
        match self.placement_state_of(id) {
            Some(state) if state.placement == PlacementView::Cloud => Place::Cloud {
                root: state.runs_on.clone().unwrap_or_else(|| id.to_owned()),
                machine: state.machine.clone(),
                status: state.machine_state.clone(),
            },
            _ => Place::Local,
        }
    }

    /// The open channel's merge runner, with what its queue holds.
    fn swarm_runner(&self) -> Option<RunnerSource> {
        let channel = self.open_channel()?;
        let instance = self.programmed_instance_in(ProgrammedAgent::MergeRunner, &channel.id)?;
        let entries = self
            .open_channel_queue()
            .map_or(&[][..], |q| &q.entries[..]);
        let running = (entries.iter())
            .find(|entry| entry.state == MergeStateView::Running)
            .map(|entry| (entry.id.clone(), entry.branch.clone(), entry.agent.clone()));
        let queued = (entries.iter())
            .filter(|entry| entry.state == MergeStateView::Queued)
            .count();
        Some(RunnerSource {
            code: instance.code.clone(),
            state: instance.state,
            place: instance.place.clone(),
            running,
            queued,
        })
    }
}
