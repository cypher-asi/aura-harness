//! The chat panel's SWARM tab, for an open channel: a live tree of who
//! does what. The channel on top, then its coordinator, the leads and
//! members under it, the members each lead runs, and the subagents each
//! member started; each with its task, its stage in the software factory
//! and its plan's progress, whether it works, is held or failed, where it
//! runs, what waits in its queue, and where its branch is in the merge
//! queue.
//!
//! Nothing new is asked of the session: the tree is built from what the
//! app already keeps of the open channel, live (its members with their
//! task and factory stage, each member's todos and queue, the channel's
//! merge queue), each time the tab is drawn ([`App::refresh_swarm`]).
//! [`tree`] works out the nodes, [`merge`] each one's place in the merge
//! queue and [`rows`] what shows with what the user folded. The rows are
//! the shared list rows, so the desktop draws them as it draws MEMBERS.
//! A click on a row opens that agent's chat ([`pointer`]).
//!
//! A strip at the tab's top ([`view`]) switches to the graph instead
//! ([`graph`]): the same tree grouped into the machines its agents run
//! on, with wires from the machines of the agents that run others.
//!
//! SWARM keeps the input box away as TERMINAL does
//! (`ChatTab::minimizes_input`, `App::input_minimized`): the chat panel
//! runs down to the footer, whose status line stays, and the desktop
//! slides the box out and back on the same motion. As TERMINAL opens
//! without its box every time, so does SWARM; there is no minimized state
//! to remember. Esc goes back to CHAT and the box, as it leaves TERMINAL;
//! a typed character or a paste brings the box back and goes into it;
//! Enter, Backspace and Delete bring it back without touching the draft;
//! other keys bound for the hidden input do nothing, but PageUp and
//! PageDown, which scroll the tree (`app::keys::hidden_input`).

pub mod graph;
pub mod merge;
pub(crate) mod pointer;
pub mod rows;
pub mod tree;
pub mod view;

use super::App;
use crate::events::AgentSummary;
use ratatui::layout::Rect;
use rows::{visible_rows, SwarmFolds, SwarmRow};
use std::time::{Duration, Instant};
use tree::{AgentLive, SwarmTree, TreeSources};
use view::SwarmView;

/// How often SWARM is drawn again while a merge under test shows on it,
/// so its percent moves.
pub const TESTING_REDRAW: Duration = Duration::from_secs(2);

/// The SWARM tab: whether it is open, the tree as last built, what the
/// user folded, and where its rows were drawn; which view it shows, the
/// graph, and the strip that switches views.
#[derive(Debug, Default)]
pub struct SwarmState {
    /// Whether SWARM is the chat panel's open tab
    open: bool,
    /// List or Graph
    view: SwarmView,
    tree: SwarmTree,
    graph: graph::GraphState,
    /// Where the strip drew each view's chip last frame
    strip: Vec<(Rect, SwarmView)>,
    /// The rows the tree shows, from the top
    rows: Vec<SwarmRow>,
    folds: SwarmFolds,
    /// The first row on screen
    first: usize,
    /// Where each row on screen was drawn last frame, with its index in
    /// `rows`
    drawn: Vec<(Rect, usize)>,
    /// Content spans on agent and channel rows, excluding guides and padding.
    links: Vec<Rect>,
    /// When the tab is drawn again for a merge under test
    due: Option<Instant>,
}

impl SwarmState {
    /// Whether SWARM is the chat panel's open tab.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Open or close the tab; opened, it starts at its top.
    pub(crate) fn set_open(&mut self, open: bool) {
        if open && !self.open {
            self.first = 0;
        }
        self.open = open;
        if !open {
            self.drawn.clear();
            self.links.clear();
            self.strip.clear();
            self.graph.forget_drawn();
            self.due = None;
        }
    }

    /// The tree as last built.
    #[must_use]
    pub const fn tree(&self) -> &SwarmTree {
        &self.tree
    }

    /// The rows it shows, from the top.
    #[must_use]
    pub fn rows(&self) -> &[SwarmRow] {
        &self.rows
    }

    /// Whether node `id` is folded over its children.
    #[must_use]
    pub fn is_folded(&self, id: &str) -> bool {
        self.folds.folded.contains(id)
    }

    /// Whether the finished children of `parent` (the roots' for `None`)
    /// show.
    #[must_use]
    pub fn finished_open(&self, parent: Option<usize>) -> bool {
        let key = SwarmFolds::finished_key(&self.tree, parent);
        self.folds.finished_open.contains(&key)
    }

    /// Whether the archived members show.
    #[must_use]
    pub const fn archived_open(&self) -> bool {
        self.folds.archived_open
    }

    /// Replace the tree with `tree` and lay its rows out again.
    fn rebuild(&mut self, tree: SwarmTree) {
        self.tree = tree;
        self.rows = visible_rows(&self.tree, &self.folds);
        self.first = self.first.min(self.rows.len().saturating_sub(1));
    }

    /// Scroll `delta` rows, down for a positive one, inside the rows; in
    /// the graph, pan as far.
    pub(crate) fn scroll_by(&mut self, delta: isize) {
        if self.view == SwarmView::Graph {
            #[allow(clippy::cast_precision_loss)] // a few rows a notch
            self.graph.pan_by(0.0, delta as f32);
            return;
        }
        let last = self.rows.len().saturating_sub(1);
        self.first = self.first.saturating_add_signed(delta).min(last);
    }

    /// Keep the first row on screen such that `visible` lines are filled
    /// when they can be, and return it.
    pub(crate) fn sync_scroll(&mut self, visible: usize) -> usize {
        let mut lines = 0;
        let mut top = self.rows.len();
        while top > 0 {
            let span = self.rows[top - 1].span();
            if lines + span > visible {
                break;
            }
            lines += span;
            top -= 1;
        }
        self.first = self.first.min(top);
        self.first
    }

    /// Remember where the rows on screen were drawn: each with its index
    /// in [`Self::rows`]. A frame that drew none clears them.
    pub(crate) fn set_drawn(&mut self, drawn: Vec<(Rect, usize)>, links: Vec<Rect>) {
        self.drawn = drawn;
        self.links = links;
    }

    /// Whether a merge under test is among the rows on screen.
    fn shows_testing(&self) -> bool {
        self.drawn.iter().any(|&(_, at)| {
            let node = match self.rows.get(at) {
                Some(SwarmRow::Node(node)) => self.tree.nodes.get(*node),
                _ => None,
            };
            node.is_some_and(|node| matches!(node.merge, Some(merge::MergeBadge::Testing { .. })))
        })
    }

    /// Note, once its rows are drawn at `now`, when the tab is to be drawn
    /// again: soon while a merge under test shows, else never.
    pub(crate) fn note_due(&mut self, now: Instant) {
        self.due = self.shows_testing().then(|| now + TESTING_REDRAW);
    }

    /// Note, once the graph is drawn at `now`, when it is to be drawn
    /// again: soon while the queue has a merge under test (`testing`),
    /// else never.
    pub(crate) fn note_graph_due(&mut self, testing: bool, now: Instant) {
        self.due = testing.then(|| now + TESTING_REDRAW);
    }
}

impl App {
    /// The SWARM tab.
    #[must_use]
    pub(crate) const fn swarm(&self) -> &SwarmState {
        &self.swarm
    }

    pub(crate) fn swarm_mut(&mut self) -> &mut SwarmState {
        &mut self.swarm
    }

    /// Build the open channel's tree again from what the app holds of it
    /// now; with no channel open, it is empty.
    pub(crate) fn refresh_swarm(&mut self) {
        let tree = match self.open_channel() {
            Some(channel) => {
                let agent_of = |label: &str| self.agent_link_target(label);
                let live = |member: &AgentSummary| self.agent_live(member);
                SwarmTree::build(&TreeSources {
                    channel,
                    queue: self.open_channel_queue(),
                    now: chrono::Utc::now().timestamp(),
                    agent_of: &agent_of,
                    live: &live,
                })
            }
            None => SwarmTree::default(),
        };
        self.swarm.rebuild(tree);
    }

    /// What the app knows live of `member`: whether it works, where it
    /// runs, and its queue and todos as its chat keeps them.
    fn agent_live(&self, member: &AgentSummary) -> AgentLive {
        let hud = self.hud_of(&member.id);
        AgentLive {
            working: self.agent_thinking(member),
            cloud: self.cloud_owner(&member.id).is_some(),
            queued: hud.map_or(0, super::hud::Hud::queued),
            todos: hud
                .map(super::hud::Hud::todo_progress)
                .filter(|(_, total)| *total > 0),
        }
    }

    /// Whether SWARM is due to be drawn again for a merge under test; the
    /// next draw notes when it next is.
    pub(in crate::app) fn take_swarm_due(&mut self) -> bool {
        let due = self.swarm.open && self.swarm.due.is_some_and(|due| Instant::now() >= due);
        if due {
            self.swarm.due = None;
        }
        due
    }

    /// Fold or open what row `at` of SWARM folds: a node over its
    /// children, a finished group, or ARCHIVED.
    pub(crate) fn toggle_swarm_row(&mut self, at: usize) {
        let state = &mut self.swarm;
        let Some(row) = state.rows.get(at).copied() else {
            return;
        };
        match row {
            SwarmRow::Node(node) => {
                let Some(node) = state.tree.nodes.get(node) else {
                    return;
                };
                if !node.children.is_empty() && !state.folds.folded.remove(&node.id) {
                    state.folds.folded.insert(node.id.clone());
                }
            }
            SwarmRow::Finished { parent, .. } => {
                let key = SwarmFolds::finished_key(&state.tree, parent);
                if !state.folds.finished_open.remove(&key) {
                    state.folds.finished_open.insert(key);
                }
            }
            SwarmRow::ArchivedHeading { .. } => {
                state.folds.archived_open = !state.folds.archived_open;
            }
            SwarmRow::Channel | SwarmRow::Archived(_) => return,
        }
        state.rows = visible_rows(&state.tree, &state.folds);
        self.ticks.redraw = true;
    }
}

#[cfg(test)]
pub(crate) mod tests;
