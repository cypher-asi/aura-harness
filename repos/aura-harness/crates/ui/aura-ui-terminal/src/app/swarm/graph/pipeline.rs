//! How the open channel's work reaches its target branch, as boxes under
//! the machines of SWARM's graph: each branch an agent works on, the
//! leaves of the queue's tree of checks when it has one, the runner (the
//! tree's root) and the target branch.
//!
//! Pure: from the merge queue as the session sent it
//! ([`PipelineSources`]). The queue says where each entry is in its tree
//! (`MergeEntryView::place`) and how many leaves that has
//! (`MergeQueueView::leaves`). With one leaf or none there is no tree,
//! and every branch goes straight to the runner, which lists every entry
//! under test.
//!
//! # Invariants
//!
//! - A leaf is a worker on the runner's machine: it is a box of its own
//!   kind, never a machine.
//! - A branch has an edge down only while an entry of it waits or runs:
//!   one not in the queue yet, or whose entry failed, has none.
//! - An entry under test is listed in one box below its branch: the leaf
//!   that holds it, else the runner's.
//! - Every leaf has an edge to the runner, and the runner one to the
//!   target.

mod rows;

use super::super::tree::{SwarmNode, SwarmTree};
use super::model::{Machine, MachineKind, RunnerSource, SwarmGraph};
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView, TreeAtView, TreePlaceView};

/// Entries a leaf or the runner lists before `+N more`.
pub const SHOWN: usize = 4;

/// Landings the target's box lists, the newest first.
pub const LANDINGS: usize = 3;

/// The key and name of the box of a queue that tests on this computer.
pub const QUEUE_KEY: &str = "queue";
pub const QUEUE_NAME: &str = "merge queue";

/// The key of the target's box.
pub const TARGET_KEY: &str = "target";

/// What the pipeline is built from.
pub struct PipelineSources<'a> {
    pub queue: &'a MergeQueueView,
    /// Unix seconds, for how far a merge under test is and how long ago
    /// one landed
    pub now: i64,
    /// The hex id of the agent a merge entry's label names, when known
    pub agent_of: &'a dyn Fn(&str) -> Option<String>,
    /// The branch the agent with this hex id has checked out, when known
    pub branch_of: &'a dyn Fn(&str) -> Option<String>,
}

/// Where a waiting or running entry is below its branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Held by this leaf, from 0
    Leaf(usize),
    /// In the runner's box: under test there, at the root or alone
    Runner,
    /// Waiting its turn for the runner, in no box
    Line,
}

/// Where `entry` is below its branch, in a queue with a tree (`tree`) or
/// without; `None` once it finished.
#[must_use]
pub fn stop_of(entry: &MergeEntryView, tree: bool) -> Option<Stop> {
    use TreeAtView::{Alone, Checking, Narrowing, Passed, Root, Waiting};
    let running = match entry.state {
        MergeStateView::Running => true,
        MergeStateView::Queued => false,
        _ => return None,
    };
    Some(match entry.place.filter(|_| tree) {
        Some(TreePlaceView {
            leaf: Some(leaf),
            at: Waiting | Checking | Narrowing | Passed,
        }) => Stop::Leaf(leaf),
        Some(TreePlaceView {
            at: Root | Alone, ..
        }) => Stop::Runner,
        _ if running => Stop::Runner,
        _ => Stop::Line,
    })
}

/// Whether `entry` waits or runs.
const fn is_open(entry: &MergeEntryView) -> bool {
    matches!(
        entry.state,
        MergeStateView::Queued | MergeStateView::Running
    )
}

/// How many leaves the tree of `queue` has: 0 with no tree. A queue that
/// says it has none, while an entry says a leaf holds it, has a tree.
fn leaf_count(queue: &MergeQueueView) -> usize {
    let said = if queue.leaves > 1 { queue.leaves } else { 0 };
    let held = (queue.entries.iter())
        .filter(|entry| is_open(entry))
        .filter_map(|entry| entry.place?.leaf)
        .map(|leaf| leaf + 1)
        .max()
        .unwrap_or(0);
    said.max(held)
}

/// A branch with a box: the tree's nodes that work on it, and its
/// entries to show.
struct Branch<'a> {
    name: String,
    nodes: Vec<usize>,
    entries: Vec<&'a MergeEntryView>,
}

impl SwarmGraph {
    /// Add the pipeline of `from` under the machines: `machine_of` is
    /// each tree node's machine, `runner` the queue's runner when the
    /// channel has one.
    pub(super) fn add_pipeline(
        &mut self,
        tree: &SwarmTree,
        machine_of: &[usize],
        runner: Option<&RunnerSource>,
        from: &PipelineSources<'_>,
    ) {
        let leaves = leaf_count(from.queue);
        let stop = |entry: &MergeEntryView| stop_of(entry, leaves > 0);
        // Oldest first: the order the queue runs them in.
        let entries: Vec<&MergeEntryView> = from.queue.entries.iter().rev().collect();
        let at = |stop_wanted: Stop| -> Vec<&MergeEntryView> {
            (entries.iter().copied())
                .filter(|entry| stop(entry) == Some(stop_wanted))
                .collect()
        };
        let branches = branches_of(tree, from, &entries);
        let first_branch = self.machines.len();
        for branch in &branches {
            let key = format!("branch:{}", branch.name);
            let mut machine = Machine::new(MachineKind::Branch, key, branch.name.clone());
            machine.slots = rows::branch_slots(from, tree, (&branch.nodes, &branch.entries));
            self.machines.push(machine);
        }
        let first_leaf = self.machines.len();
        for leaf in 0..leaves {
            self.machines
                .push(rows::leaf_box(from, leaf, &at(Stop::Leaf(leaf))));
        }
        let runner_at = self.machines.len();
        let waiting = at(Stop::Line).len();
        let here = at(Stop::Runner);
        self.machines
            .push(rows::runner_box(from, runner, leaves, (&here, waiting)));
        let target_at = self.machines.len();
        self.machines.push(rows::target_box(from, &entries));

        for (index, branch) in branches.iter().enumerate() {
            let branch_at = first_branch + index;
            for machine in branch.nodes.iter().filter_map(|&node| machine_of.get(node)) {
                self.join(*machine, branch_at);
            }
            for entry in &branch.entries {
                match stop(entry) {
                    Some(Stop::Leaf(leaf)) => self.join(branch_at, first_leaf + leaf),
                    Some(Stop::Runner | Stop::Line) => self.join(branch_at, runner_at),
                    None => {}
                }
            }
        }
        for leaf in 0..leaves {
            self.join(first_leaf + leaf, runner_at);
        }
        self.join(runner_at, target_at);
    }
}

/// The branches with a box, in the tree order of the first agent on
/// each: every waiting or running entry of an agent in `tree`; with none,
/// its newest entry while that is a failure still to fix; with neither,
/// the branch it has checked out, when the queue never saw it and it is
/// not the target.
fn branches_of<'a>(
    tree: &SwarmTree,
    from: &PipelineSources<'a>,
    entries: &[&'a MergeEntryView],
) -> Vec<Branch<'a>> {
    let owners: Vec<Option<usize>> = (entries.iter())
        .map(|entry| {
            let id = entry.agent.as_deref().and_then(from.agent_of)?;
            tree.nodes.iter().position(|node| node.id == id)
        })
        .collect();
    let mut out: Vec<Branch<'a>> = Vec::new();
    for (index, node) in tree.nodes.iter().enumerate() {
        let own = || {
            (entries.iter().zip(&owners))
                .filter(move |(_, owner)| **owner == Some(index))
                .map(|(entry, _)| *entry)
        };
        let mut shown: Vec<&MergeEntryView> = own().filter(|entry| is_open(entry)).collect();
        if shown.is_empty() {
            let newest = own()
                .filter(|entry| entry.state != MergeStateView::Superseded)
                .max_by(|a, b| a.changed().cmp(b.changed()));
            shown.extend(newest.filter(|entry| entry.state == MergeStateView::Failed));
        }
        for entry in &shown {
            add_branch(&mut out, &entry.branch, index, Some(entry));
        }
        if shown.is_empty() {
            if let Some(branch) = unshipped(from, node, entries) {
                add_branch(&mut out, &branch, index, None);
            }
        }
    }
    out
}

/// Put node `node`, and `entry` when it has one, in the box of `branch`,
/// added when new.
fn add_branch<'a>(
    out: &mut Vec<Branch<'a>>,
    branch: &str,
    node: usize,
    entry: Option<&'a MergeEntryView>,
) {
    let at = out.iter().position(|known| known.name == branch);
    let at = at.unwrap_or_else(|| {
        out.push(Branch {
            name: branch.to_owned(),
            nodes: Vec::new(),
            entries: Vec::new(),
        });
        out.len() - 1
    });
    let found = &mut out[at];
    if !found.nodes.contains(&node) {
        found.nodes.push(node);
    }
    if let Some(entry) = entry {
        if !found.entries.iter().any(|known| known.id == entry.id) {
            found.entries.push(entry);
        }
    }
}

/// The branch `node` has checked out, when it is not the target and no
/// entry the queue shows is of it.
fn unshipped(
    from: &PipelineSources<'_>,
    node: &SwarmNode,
    entries: &[&MergeEntryView],
) -> Option<String> {
    let branch = (from.branch_of)(&node.id)?;
    let branch = branch.trim();
    let known = entries.iter().any(|entry| entry.branch == branch);
    (!branch.is_empty() && branch != from.queue.target && !known).then(|| branch.to_owned())
}
