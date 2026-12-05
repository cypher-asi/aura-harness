//! The pointer on the SWARM tab: a row under it lights, and a click opens
//! that agent's chat as a click on its MEMBERS row does
//! ([`App::open_channel_member`]): the coordinator's and the channel's
//! rows go back to the channel's chat, an archived member opens its
//! archived chat. A click on a node's icon column, when it has children,
//! folds or opens them instead, and a click on a `N finished` row or on
//! ARCHIVED folds or opens what it heads.

use super::rows::SwarmRow;
use crate::animation::AURA_WIDTH;
use crate::app::{contains, App};
use crate::components::ROW_INSET;

/// Columns each level of the tree indents a row: its guide's padding
/// and line (`renderer::agents::projects::spawn_guides`).
const LEVEL_COLUMNS: usize = AURA_WIDTH + 2;

impl App {
    /// The index of the SWARM row drawn at a screen cell last frame.
    #[must_use]
    pub(crate) fn swarm_row_at(&self, column: u16, row: u16) -> Option<usize> {
        if !self.swarm.is_open() || self.detail.view.is_some() {
            return None;
        }
        self.swarm
            .drawn
            .iter()
            .find(|(area, _)| contains(Some(*area), column, row))
            .map(|&(_, at)| at)
    }

    /// A left click on SWARM. Returns whether it was on a row.
    pub(crate) fn click_swarm(&mut self, column: u16, row: u16) -> bool {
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
