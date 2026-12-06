//! SWARM's graph: the open channel's machines (this computer, each cloud
//! machine), the agents in each machine's slots, and wires from the
//! machines of coordinators and leads to the machines of the members they
//! run; under them, how their work reaches the target branch: each
//! agent's branch, the leaves of the merge queue's tree of checks when it
//! has one, the queue's runner and the target, wired in that order.
//!
//! [`model`] groups the tree's agents by where they run, [`pipeline`]
//! adds the stops of the merge queue, [`text`] measures what each box
//! and slot says, [`layout`] puts the boxes on a canvas of cells and
//! [`route`] wires them. All are rebuilt from what the app holds each
//! time the tab is drawn ([`App::refresh_swarm_graph`]), as the list is,
//! so the graph follows members as they start, move and finish.
//!
//! The canvas is drawn on the grid at zoom 1 and looked at through a
//! [`Viewport`], as the GRAPH tab's canvas is. Until the user pans it the
//! view stays home: the graph's top, centred across it. Once panned it
//! goes wherever it is taken, on the canvas or off it, as GRAPH's does,
//! until the graph is shown again. A front end that works canvases
//! itself pans and clicks it as it does GRAPH's (`App::pointer_canvas`),
//! within the cells nothing was drawn over ([`GraphState::clip`]).

pub mod layout;
pub mod model;
pub mod pipeline;
mod route;
#[cfg(test)]
pub(crate) mod tests;
pub mod text;

use super::super::App;
use crate::canvas::viewport::{cell_runs, CanvasView, Viewport};
use crate::events::{MergeStateView, ProgrammedAgent};
use crate::host::PlacementView;
use layout::GraphLayout;
use model::{GraphSources, Place, RunnerSource, SlotFill, SwarmGraph};
use pipeline::PipelineSources;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use text::BoxText;

/// The graph as last built and laid out, where it is looked at, and
/// where its slots were drawn.
#[derive(Debug, Default)]
pub struct GraphState {
    graph: SwarmGraph,
    layout: GraphLayout,
    viewport: Viewport,
    /// The user moved the view: it stays where they took it
    detached: bool,
    /// Each slot on screen last frame: where, and its index in the
    /// layout's slots
    drawn: Vec<(Rect, usize)>,
    /// The cells the graph was drawn in this frame, as it left them
    painted: Option<(Rect, Vec<Cell>)>,
    /// The parts of where it was drawn nothing was drawn over since
    clip: Vec<Rect>,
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

    /// Replace the graph with `graph`; it is laid out once its words are
    /// measured ([`Self::lay_out`]).
    pub(crate) fn rebuild(&mut self, graph: SwarmGraph) {
        self.graph = graph;
    }

    /// Lay the graph out, its words measured as `texts`, for a panel
    /// `width` columns wide.
    pub(crate) fn lay_out(&mut self, texts: &[BoxText], width: u16) {
        self.layout = GraphLayout::new(&self.graph, texts, width);
    }

    /// The graph is drawn in `area` this frame: keep the view home until
    /// the user moves it, and return the canvas cell at the area's top
    /// left, which may be left of or above the graph.
    pub(crate) fn place(&mut self, area: Rect) -> (i32, i32) {
        if !self.detached {
            self.viewport.set_pan(self.home(area));
        }
        let pan = self.viewport.pan();
        self.viewport
            .set_view(Some(CanvasView { area, pan }), false);
        (whole(pan.0), whole(pan.1))
    }

    /// Where the view rests in `area` before the user pans it: the
    /// graph's top, centred across it.
    fn home(&self, area: Rect) -> (f32, f32) {
        let spare = self.layout.size.0.saturating_sub(area.width);
        (f32::from(spare / 2), 0.0)
    }

    /// Move the view `dx` × `dy` cells, on the canvas or off it any
    /// distance; it stays there until the graph is shown again. Returns
    /// whether it moved.
    pub(crate) fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        if (dx == 0.0 && dy == 0.0) || !self.viewport.pan_by(dx, dy) {
            return false;
        }
        self.detached = true;
        true
    }

    /// The canvas cell at the top left of the view, whole, as it is
    /// drawn.
    #[must_use]
    pub fn pan(&self) -> (f32, f32) {
        let (x, y) = self.viewport.pan();
        (x.floor(), y.floor())
    }

    /// Where the graph was drawn this frame, if it was.
    #[must_use]
    pub fn area(&self) -> Option<Rect> {
        self.viewport.view().map(|view| view.area)
    }

    /// The parts of [`Self::area`] nothing was drawn over this frame.
    #[must_use]
    pub fn clip(&self) -> &[Rect] {
        &self.clip
    }

    /// Remember where each slot on screen was drawn, with its index in
    /// the layout's slots.
    pub(crate) fn set_drawn(&mut self, drawn: Vec<(Rect, usize)>) {
        self.drawn = drawn;
    }

    /// Keep the cells of `area` as the graph left them, to tell once the
    /// frame is drawn which nothing covered ([`Self::take_clip`]).
    pub(crate) fn keep_painted(&mut self, buffer: &Buffer, area: Rect) {
        let area = area.intersection(buffer.area);
        let cells = (area.top()..area.bottom())
            .flat_map(|y| (area.left()..area.right()).map(move |x| (x, y)))
            .map(|at| buffer[at].clone())
            .collect();
        self.painted = Some((area, cells));
    }

    /// Once the frame is drawn: the cells the graph was drawn in that
    /// nothing was drawn over since become its clip.
    pub(crate) fn take_clip(&mut self, buffer: &Buffer) {
        self.clip.clear();
        let Some((area, cells)) = self.painted.take() else {
            return;
        };
        let width = usize::from(area.width);
        self.clip = cell_runs(area, |x, y| {
            let at = usize::from(y - area.y) * width + usize::from(x - area.x);
            cells.get(at) == Some(&buffer[(x, y)])
        });
    }

    /// Not drawn this frame (yet): forget where it was, keeping the view.
    pub(crate) fn hide(&mut self) {
        self.drawn.clear();
        self.viewport.set_view(None, false);
        self.painted = None;
        self.clip.clear();
    }

    /// The graph went off screen: forget where it was drawn, and bring
    /// the view home for when it shows again.
    pub(crate) fn forget_drawn(&mut self) {
        self.hide();
        self.viewport.end_drag();
        self.detached = false;
    }

    /// The index of the slot drawn at a screen cell last frame.
    #[must_use]
    pub(crate) fn slot_at(&self, column: u16, row: u16) -> Option<usize> {
        (self.drawn.iter())
            .find(|(area, _)| area.contains((column, row).into()))
            .map(|&(_, at)| at)
    }

    /// The index of the slot at canvas point `(x, y)`, in cells.
    #[must_use]
    pub(crate) fn slot_at_point(&self, x: f32, y: f32) -> Option<usize> {
        let reach = 0.0..f32::from(u16::MAX);
        if !(reach.contains(&x) && reach.contains(&y)) {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked above
        let at = (x.floor() as u16, y.floor() as u16);
        (self.layout.slots.iter()).position(|(_, _, rect)| rect.contains(at.into()))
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

/// The whole cells of a pan, which may be negative.
fn whole(value: f32) -> i32 {
    // A pan is finite; one past i32's reach draws nothing either way.
    #[allow(clippy::cast_possible_truncation)]
    let cells = value.floor().clamp(-1.0e9, 1.0e9) as i32;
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
    /// says each agent runs and what the channel's merge queue holds. It
    /// is laid out once its words are measured ([`GraphState::lay_out`]).
    pub(crate) fn refresh_swarm_graph(&mut self) {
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
        self.swarm.graph.rebuild(graph);
    }

    /// SWARM's graph, when it is drawn this frame, nothing covers the tab
    /// and no dialog takes the pointer.
    pub(crate) fn swarm_graph_shown(&self) -> Option<&GraphState> {
        let graph = &self.swarm.graph;
        let shown = self.swarm.is_open()
            && self.swarm.view == super::view::SwarmView::Graph
            && self.detail.view.is_none()
            && self.modal().is_none()
            && graph.area().is_some();
        shown.then_some(graph)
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
