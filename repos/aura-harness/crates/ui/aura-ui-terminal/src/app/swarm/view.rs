//! How SWARM shows the channel: as the list tree, or as the graph of its
//! machines. The strip at the top of the tab switches between them
//! ([`App::click_swarm_strip`]), and the choice is the user's, kept with
//! the saved selection between runs (`LastSelection::swarm_view`).

use super::super::App;
use crate::app::contains;
use ratatui::layout::Rect;
use serde::{Deserialize, Serialize};

/// What SWARM shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmView {
    /// The live tree, a row an agent
    #[default]
    List,
    /// The machines, each with the agents in its slots, and wires from
    /// the machines of the agents that run others
    Graph,
}

impl SwarmView {
    /// Both, in the strip's order.
    pub const ALL: [Self; 2] = [Self::List, Self::Graph];

    /// The strip's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::List => "List",
            Self::Graph => "Graph",
        }
    }
}

impl App {
    /// What SWARM shows.
    #[must_use]
    pub const fn swarm_view(&self) -> SwarmView {
        self.swarm.view
    }

    /// Show SWARM as `view`.
    pub fn set_swarm_view(&mut self, view: SwarmView) {
        if self.swarm.view != view {
            self.swarm.view = view;
            self.swarm.drawn.clear();
            self.swarm.graph.forget_drawn();
            self.ticks.redraw = true;
        }
    }

    /// Where the strip drew each view's chip last frame.
    pub(crate) fn set_swarm_strip(&mut self, chips: Vec<(Rect, SwarmView)>) {
        self.swarm.strip = chips;
    }

    /// The view whose chip is at a screen cell, while SWARM is open and
    /// nothing covers it.
    #[must_use]
    pub(crate) fn swarm_view_at(&self, column: u16, row: u16) -> Option<SwarmView> {
        if !self.swarm.is_open() || self.detail.view.is_some() {
            return None;
        }
        (self.swarm.strip.iter())
            .find(|(area, _)| contains(Some(*area), column, row))
            .map(|&(_, view)| view)
    }

    /// A click on the strip shows the view clicked. Returns whether it
    /// was on a chip.
    pub(crate) fn click_swarm_strip(&mut self, column: u16, row: u16) -> bool {
        let Some(view) = self.swarm_view_at(column, row) else {
            return false;
        };
        self.set_swarm_view(view);
        true
    }
}
