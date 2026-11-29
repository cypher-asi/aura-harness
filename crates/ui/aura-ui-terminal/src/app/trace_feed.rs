//! The TRACE side tab: a live feed of recorded steps (model calls, tool
//! calls, harness decisions, rewards), newest last. Every agent's steps
//! are kept, in the order they arrived; the tab lists those of the agents
//! the side panel's scope lets through. Enter or a click opens the
//! highlighted step as JSON; `g` opens it in the run graph.

use crate::app::wheel_views::WheelList;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, VecDeque};

use super::file_view::FileView;
use super::graph::node_title;
use super::processes::SIDE_PAGE;
use super::side_scope::AgentFilter;
use super::trace_json::{node_json, NodeLink};
use super::{App, DetailView};
use crate::events::{TraceNode, TraceNodeStatus, UiEvent};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

/// Entries kept in the feed for each agent.
const FEED_CAP: usize = 300;

/// Node kinds shown in the feed; runs and turns are structure only.
const FEED_KINDS: [&str; 4] = ["iteration", "tool_call", "decision", "reward"];

/// The agent, run and node id of a step.
type StepKey = (String, String, String);

/// One feed row.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedEntry {
    /// Hex id of the agent whose step it is.
    pub agent_id: String,
    /// Run the node belongs to.
    pub run_id: String,
    /// The node as last updated.
    pub node: TraceNode,
}

impl FeedEntry {
    fn key(&self) -> StepKey {
        (
            self.agent_id.clone(),
            self.run_id.clone(),
            self.node.id.clone(),
        )
    }
}

/// Live feed state.
#[derive(Debug, Default)]
pub struct TraceFeed {
    /// Every agent's steps, by the number of their arrival
    entries: BTreeMap<u64, FeedEntry>,
    /// Arrival number of the next new step
    next: u64,
    /// Arrival number of each step kept
    arrivals: HashMap<StepKey, u64>,
    /// Arrival numbers of each agent's steps, oldest first
    by_agent: HashMap<String, VecDeque<u64>>,
    /// Agents whose steps are listed
    filter: AgentFilter,
    /// Rows listed, listed again only when next wanted after they
    /// changed: steps come many times a frame, and the rows are wanted
    /// only while the tab is drawn or used
    listed: OnceCell<Listed>,
    /// Where the highlight was when the rows were last dropped to be
    /// listed again
    highlight: Highlight,
    /// Keep the newest entry highlighted as entries arrive.
    pinned: bool,
}

/// The TRACE rows listed, as their steps' arrival numbers, oldest first,
/// and the highlighted one.
#[derive(Debug, Default)]
struct Listed {
    rows: Vec<u64>,
    selected: usize,
}

/// Where the highlight goes when the rows are listed again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Highlight {
    /// On the newest row, following new ones
    #[default]
    Newest,
    /// On the step that arrived `arrival`th while it is listed, else on
    /// row `row`
    On { arrival: u64, row: usize },
}

impl TraceFeed {
    /// Rows listed, oldest first.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &FeedEntry> {
        Rows {
            rows: self.listed().rows.iter(),
            entries: &self.entries,
        }
    }

    /// Number of rows listed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.listed().rows.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.listed().rows.is_empty()
    }

    /// Steps of agents the filter leaves out.
    #[must_use]
    pub fn hidden(&self) -> usize {
        self.entries.len().saturating_sub(self.len())
    }

    /// Highlighted row.
    #[must_use]
    pub fn selected(&self) -> usize {
        self.listed().selected
    }

    /// Rows listed with a warning or error.
    #[must_use]
    pub fn issues(&self) -> usize {
        self.entries()
            .filter(|e| {
                matches!(
                    e.node.status,
                    TraceNodeStatus::Warn | TraceNodeStatus::Error
                )
            })
            .count()
    }

    /// Add or update nodes of `agent_id`'s run `run_id`. A step updated
    /// keeps its row, so only a new step of an agent listed has the rows
    /// listed again.
    pub fn push(&mut self, agent_id: &str, run_id: &str, nodes: &[TraceNode]) {
        for node in nodes {
            if !FEED_KINDS.contains(&node.kind.as_str()) {
                continue;
            }
            let key = (agent_id.to_string(), run_id.to_string(), node.id.clone());
            let kept = self.arrivals.get(&key);
            if let Some(entry) = kept.and_then(|arrival| self.entries.get_mut(arrival)) {
                entry.node = node.clone();
                continue;
            }
            if self.lists(agent_id) {
                self.mark_stale();
            }
            self.add(key, node.clone());
        }
    }

    /// Keep `node` as the newest step `key` names, dropping its agent's
    /// oldest step past the cap.
    fn add(&mut self, key: StepKey, node: TraceNode) {
        let arrival = self.next;
        self.next += 1;
        let order = self.by_agent.entry(key.0.clone()).or_default();
        order.push_back(arrival);
        let dropped = if order.len() > FEED_CAP {
            order.pop_front()
        } else {
            None
        };
        let entry = FeedEntry {
            agent_id: key.0.clone(),
            run_id: key.1.clone(),
            node,
        };
        self.entries.insert(arrival, entry);
        self.arrivals.insert(key, arrival);
        if let Some(entry) = dropped.and_then(|oldest| self.entries.remove(&oldest)) {
            self.arrivals
                .remove(&(entry.agent_id, entry.run_id, entry.node.id));
        }
    }

    /// Whether the filter lists `agent_id`'s steps.
    fn lists(&self, agent_id: &str) -> bool {
        self.filter
            .as_ref()
            .is_none_or(|agents| agents.contains(agent_id))
    }

    /// List only the steps of the agents `filter` lets through, keeping
    /// the highlight on the same step, or on the newest one when it was.
    pub fn set_filter(&mut self, filter: AgentFilter) {
        if filter == self.filter {
            return;
        }
        self.mark_stale();
        self.filter = filter;
    }

    /// Have the rows listed again when next wanted, noting where the
    /// highlight is to put it back there. Rows already dropped keep what
    /// was noted when they were.
    fn mark_stale(&mut self) {
        if let Some(listed) = self.listed.take() {
            let follows = self.pinned || listed.selected + 1 >= listed.rows.len();
            self.highlight = match listed.rows.get(listed.selected) {
                Some(&arrival) if !follows => Highlight::On {
                    arrival,
                    row: listed.selected,
                },
                _ => Highlight::Newest,
            };
        }
    }

    /// The rows listed, listed again first when they changed: the
    /// highlight goes on the newest row when it followed the newest, else
    /// on its step while that is listed, else on the row in its place.
    fn listed(&self) -> &Listed {
        self.listed.get_or_init(|| {
            let rows = self.rows();
            let last = rows.len().saturating_sub(1);
            let selected = match self.highlight {
                Highlight::Newest => last,
                Highlight::On { arrival, row } => {
                    rows.binary_search(&arrival).unwrap_or(row).min(last)
                }
            };
            Listed { rows, selected }
        })
    }

    /// Arrival numbers of the steps the filter lets through, oldest first.
    fn rows(&self) -> Vec<u64> {
        let Some(agents) = &self.filter else {
            return self.entries.keys().copied().collect();
        };
        let mut rows: Vec<u64> = agents
            .iter()
            .filter_map(|agent| self.by_agent.get(agent))
            .flatten()
            .copied()
            .collect();
        rows.sort_unstable();
        rows
    }

    fn at_end(&self) -> bool {
        let listed = self.listed();
        listed.selected + 1 >= listed.rows.len()
    }

    /// Move the highlight by `delta` rows.
    pub fn move_by(&mut self, delta: isize) {
        self.highlight_with(|selected| selected.saturating_add_signed(delta));
    }

    /// Highlight `index` (clamped).
    pub fn select(&mut self, index: usize) {
        self.highlight_with(|_| index);
    }

    /// Highlight the row `to` gives for the one highlighted, on the rows
    /// as listed now; the last row follows new ones.
    fn highlight_with(&mut self, to: impl FnOnce(usize) -> usize) {
        self.listed();
        if let Some(listed) = self.listed.get_mut() {
            let last = listed.rows.len().saturating_sub(1);
            listed.selected = to(listed.selected).min(last);
            self.pinned = listed.selected == last;
        }
    }

    /// Highlighted entry.
    #[must_use]
    pub fn selected_entry(&self) -> Option<&FeedEntry> {
        let listed = self.listed();
        let arrival = listed.rows.get(listed.selected)?;
        self.entries.get(arrival)
    }

    /// Where the highlight is: following the newest step, or on a step.
    pub(super) fn place(&self) -> FeedPlace {
        match self.selected_entry() {
            Some(entry) if !self.pinned && !self.at_end() => FeedPlace::Step(entry.key()),
            _ => FeedPlace::Newest,
        }
    }

    /// Put the highlight back at `place`; on a step no longer listed it
    /// stays where it is.
    pub(super) fn put_back(&mut self, place: &FeedPlace) {
        match place {
            FeedPlace::Newest => self.select(usize::MAX),
            FeedPlace::Step(key) => {
                let row = (self.arrivals.get(key))
                    .and_then(|arrival| self.listed().rows.binary_search(arrival).ok());
                if let Some(row) = row {
                    self.select(row);
                }
            }
        }
    }
}

/// The entries of the rows listed. Skipping rows skips looking their
/// entries up, as the renderer skips every row above the screen.
struct Rows<'a> {
    rows: std::slice::Iter<'a, u64>,
    entries: &'a BTreeMap<u64, FeedEntry>,
}

impl<'a> Iterator for Rows<'a> {
    type Item = &'a FeedEntry;

    fn next(&mut self) -> Option<Self::Item> {
        let entries = self.entries;
        self.rows.find_map(|arrival| entries.get(arrival))
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        let arrival = self.rows.nth(n)?;
        self.entries.get(arrival).or_else(|| self.next())
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.rows.size_hint()
    }
}

impl ExactSizeIterator for Rows<'_> {}

/// Where the TRACE tab's highlight was (see [`TraceFeed::place`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FeedPlace {
    /// On the newest step, following new ones
    Newest,
    /// On the step with this agent, run and node id
    Step(StepKey),
}

impl App {
    /// The TRACE tab's feed.
    #[must_use]
    pub const fn trace_feed(&self) -> &TraceFeed {
        &self.trace_feed
    }

    /// Keep the highlighted feed row inside `visible` rows, returning the
    /// first row to draw.
    pub fn sync_trace_scroll(&mut self, visible: usize) -> usize {
        // While the highlight follows the newest step it moves as steps
        // come in; that is not the user moving it, so a list the wheel
        // scrolled stays where it was left.
        let feed = &self.trace_feed;
        let key = if feed.pinned || feed.at_end() {
            usize::MAX
        } else {
            feed.selected()
        };
        self.side.trace_scroll = self.panels.wheel.place_keyed(
            WheelList::Trace,
            key,
            (self.side.trace_scroll, feed.selected()),
            (visible, feed.len()),
        );
        self.side.trace_scroll
    }

    /// Where the feed rows were drawn, for mouse clicks.
    pub fn set_trace_rows_area(&mut self, area: Rect, scroll: usize) {
        self.areas.trace_rows = Some(area);
        self.areas.trace_scroll = scroll;
    }

    /// Keys of the TRACE tab.
    pub(super) fn handle_trace_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.trace_feed.move_by(-1),
            KeyCode::Down => self.trace_feed.move_by(1),
            KeyCode::PageUp => self.trace_feed.move_by(-SIDE_PAGE),
            KeyCode::PageDown => self.trace_feed.move_by(SIDE_PAGE),
            KeyCode::Home => self.trace_feed.select(0),
            KeyCode::End => self.trace_feed.select(usize::MAX),
            KeyCode::Enter => self.open_selected_trace_entry(),
            _ => {}
        }
    }

    /// Open the highlighted step over the chat panel as JSON, the way the
    /// run graph opens a node.
    pub(super) fn open_selected_trace_entry(&mut self) {
        let Some(entry) = self.trace_feed.selected_entry() else {
            return;
        };
        let node = &entry.node;
        let same_run = self.graph.run_id() == entry.run_id;
        let links: Vec<NodeLink> = node
            .links
            .iter()
            .map(|(kind, other)| {
                let label = same_run
                    .then(|| self.graph.node(other).map(|n| n.label.clone()))
                    .flatten();
                (kind.clone(), other.clone(), label)
            })
            .collect();
        let json = node_json(node, &links);
        let view = FileView::snapshot(&node_title(node), &json, "json", 1);
        self.open_detail(DetailView::File(Box::new(view)));
    }

    /// Open the highlighted entry's run in the graph with the entry
    /// selected.
    pub(super) fn open_selected_trace_in_graph(&mut self) {
        let Some(entry) = self.trace_feed.selected_entry().cloned() else {
            return;
        };
        if self.graph.run_id() == entry.run_id && self.graph.node(&entry.node.id).is_some() {
            self.graph.select_id(&entry.node.id);
            self.open_detail(DetailView::Graph);
            return;
        }
        self.pending.graph_node = Some(entry.node.id.clone());
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::OpenGraph(Some(entry.run_id)));
        }
    }
}

#[cfg(test)]
#[path = "trace_feed_tests.rs"]
mod tests;
