//! The pointer on the SWARM tab.
//!
//! - The strip at its top switches between List and Graph.
//! - In List, a row under the pointer lights, and a click opens that
//!   agent's chat as a click on its MEMBERS row does
//!   ([`App::open_channel_member`]): the coordinator's and the channel's
//!   rows go back to the channel's chat, an archived member opens its
//!   archived chat. A click on a node's icon column, when it has
//!   children, folds or opens them instead, and a click on a `N finished`
//!   row or on ARCHIVED folds or opens what it heads. The wheel scrolls
//!   the rows.
//! - In Graph, a slot under the pointer lights. A click on an agent's
//!   slot opens its chat; on the runner's, or a leaf's with no entry, the
//!   runner's panel; on an entry's (in its branch's box, a leaf's, the
//!   runner's or among the target's landings) that entry as QUEUE opens
//!   it; on the target's, the repo's page. A press on the rest of the
//!   canvas starts a drag that pans it. The wheel pans it as it pans the
//!   GRAPH tab's canvas (`canvas::viewport::wheel_pan`): up and down,
//!   and sideways with Shift held or on a wheel that tilts. A front end
//!   that works canvases itself pans and clicks it through
//!   `App::pointer_canvas` instead.

use super::graph::model::SlotFill;
use super::rows::SwarmRow;
use super::view::SwarmView;
use crate::animation::AURA_WIDTH;
use crate::app::{contains, App, HoverTarget};
use crate::canvas::viewport::wheel_pan;
use crate::components::ROW_INSET;
use crossterm::event::{KeyModifiers, MouseEventKind};

/// Columns each level of the tree indents a row: its guide's padding
/// and line (`renderer::agents::projects::spawn_guides`).
const LEVEL_COLUMNS: usize = AURA_WIDTH + 2;

/// Rows a wheel notch moves SWARM, as it does every list.
const WHEEL_ROWS: isize = 3;

impl App {
    /// The index of the SWARM row drawn at a screen cell last frame.
    #[must_use]
    pub(crate) fn swarm_row_at(&self, column: u16, row: u16) -> Option<usize> {
        if !self.swarm.is_open() || self.detail.view.is_some() {
            return None;
        }
        let &(area, at) = self
            .swarm
            .drawn
            .iter()
            .find(|(area, _)| contains(Some(*area), column, row))?;
        let target = match self.swarm.rows.get(at)? {
            SwarmRow::Finished { .. } | SwarmRow::ArchivedHeading { .. } => true,
            SwarmRow::Node(node) if row == area.y && self.on_swarm_fold(at, *node, column) => true,
            _ => self
                .swarm
                .links
                .iter()
                .any(|&link| contains(Some(link), column, row)),
        };
        target.then_some(at)
    }

    /// The graph's slot drawn at a screen cell last frame, by its index
    /// in the layout's slots.
    #[must_use]
    pub(crate) fn swarm_slot_at(&self, column: u16, row: u16) -> Option<usize> {
        let shown = self.swarm.is_open() && self.detail.view.is_none();
        let graph = self.swarm.view == SwarmView::Graph;
        (shown && graph)
            .then(|| self.swarm.graph.slot_at(column, row))
            .flatten()
    }

    /// What on SWARM lights under the pointer: a chip of the strip, a
    /// slot of the graph or a row of the list.
    pub(crate) fn hovered_swarm(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if let Some(view) = self.swarm_view_at(column, row) {
            return Some(HoverTarget::SwarmView(view));
        }
        if let Some(slot) = self.swarm_slot_at(column, row) {
            return Some(HoverTarget::SwarmSlot(slot));
        }
        self.swarm_row_at(column, row).map(HoverTarget::SwarmRow)
    }

    /// A left click on SWARM. Returns whether it was on the strip, a row,
    /// or the graph.
    pub(crate) fn click_swarm(&mut self, column: u16, row: u16) -> bool {
        if self.click_swarm_strip(column, row) {
            return true;
        }
        if self.swarm.view == SwarmView::Graph {
            return self.click_swarm_graph(column, row);
        }
        let Some(at) = self.swarm_row_at(column, row) else {
            return false;
        };
        let Some(clicked) = self.swarm.rows.get(at).copied() else {
            return false;
        };
        match clicked {
            SwarmRow::Finished { .. } | SwarmRow::ArchivedHeading { .. } => {
                self.toggle_swarm_row(at);
            }
            SwarmRow::Node(node) if self.on_swarm_fold(at, node, column) => {
                self.toggle_swarm_row(at);
            }
            SwarmRow::Node(node) => {
                let id = self.swarm.tree.nodes.get(node).map(|node| node.id.clone());
                self.open_swarm_agent(id.as_deref());
            }
            SwarmRow::Archived(node) => {
                let id = self.swarm.tree.archived.get(node).map(|n| n.id.clone());
                self.open_swarm_agent(id.as_deref());
            }
            SwarmRow::Channel => {
                let coordinator = self.open_channel().map(|c| c.coordinator_id.clone());
                self.open_swarm_agent(coordinator.as_deref());
            }
        }
        true
    }

    /// A left click on the graph: an agent's slot opens its chat, the
    /// runner's its panel, an entry's that entry, the target's the repo's
    /// page, and the rest of the canvas starts a drag.
    fn click_swarm_graph(&mut self, column: u16, row: u16) -> bool {
        if self.detail.view.is_some() {
            return false;
        }
        let Some(at) = self.swarm_slot_at(column, row) else {
            if !self.swarm.graph.on_canvas(column, row) {
                return false;
            }
            self.swarm.graph.start_drag(column, row);
            return true;
        };
        self.open_swarm_slot(at);
        true
    }

    /// Work slot `at` of the graph's layout, as a click on it does: an
    /// agent's opens its chat, the runner's its panel, an entry's that
    /// entry, the target's the repo's page; a note or an empty slot
    /// nothing.
    pub(crate) fn open_swarm_slot(&mut self, at: usize) {
        match self.swarm.graph.fill_of(at).cloned() {
            Some(SlotFill::Node(node)) => {
                let id = self.swarm.tree.nodes.get(node).map(|node| node.id.clone());
                self.open_swarm_agent(id.as_deref());
            }
            Some(SlotFill::Runner { .. }) => {
                if let Some(channel) = self.open_channel().map(|c| c.id.clone()) {
                    self.open_runner_panel_of(channel);
                }
            }
            Some(SlotFill::Entry { id, .. }) => self.open_entry_modal(&id),
            Some(SlotFill::Target { .. }) => {
                let page = self.open_channel_queue().and_then(|q| q.web.clone());
                if let Some(page) = page {
                    self.open_link(&page);
                }
            }
            Some(SlotFill::Note { .. } | SlotFill::Empty) | None => {}
        }
    }

    /// The wheel over SWARM: the list's rows scroll a row a notch; the
    /// graph pans as the GRAPH tab's canvas does, sideways with Shift held
    /// or on a wheel that tilts.
    pub(crate) fn wheel_swarm(&mut self, kind: MouseEventKind, modifiers: KeyModifiers) {
        if self.swarm.view == SwarmView::Graph {
            let sideways = modifiers.contains(KeyModifiers::SHIFT);
            #[allow(clippy::cast_precision_loss)] // three rows
            let rows = WHEEL_ROWS as f32;
            let Some((dx, dy)) = wheel_pan(kind, sideways, rows) else {
                return;
            };
            self.swarm.graph.pan_by(dx, dy);
            self.ticks.redraw = true;
            return;
        }
        match kind {
            MouseEventKind::ScrollUp => self.swarm.scroll_by(-WHEEL_ROWS),
            MouseEventKind::ScrollDown => self.swarm.scroll_by(WHEEL_ROWS),
            _ => return,
        }
        self.ticks.redraw = true;
    }

    /// The pointer moved with the button down. Returns whether a drag of
    /// the graph is under way.
    pub(crate) fn drag_swarm(&mut self, column: u16, row: u16) -> bool {
        let dragged = self.swarm.graph.drag_to(column, row);
        if dragged {
            self.ticks.redraw = true;
        }
        dragged
    }

    /// The button came up. Returns whether it ended a drag of the graph.
    pub(crate) fn release_swarm(&mut self) -> bool {
        self.swarm.graph.end_drag()
    }

    /// Whether `column` is on the icon column of node `node`, drawn on
    /// row `at`, and the node has children to fold.
    fn on_swarm_fold(&self, at: usize, node: usize, column: u16) -> bool {
        let Some(node) = self.swarm.tree.nodes.get(node) else {
            return false;
        };
        let Some(area) = self.swarm.drawn.iter().find(|(_, row)| *row == at) else {
            return false;
        };
        let start = ROW_INSET + node.level * LEVEL_COLUMNS;
        let offset = usize::from(column.saturating_sub(area.0.x));
        !node.children.is_empty() && (start..=start + AURA_WIDTH).contains(&offset)
    }

    /// Open the chat of the channel's member `id`, as its MEMBERS row does.
    fn open_swarm_agent(&mut self, id: Option<&str>) {
        if let Some(index) = id.and_then(|id| self.channel_member_index(id)) {
            self.open_channel_member(index);
        }
    }
}
