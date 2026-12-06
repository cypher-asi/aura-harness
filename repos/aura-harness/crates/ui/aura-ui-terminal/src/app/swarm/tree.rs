//! The open channel as the SWARM tab's tree: its coordinator, the leads
//! and members under it, the members each lead runs, and the subagents
//! each member started. Pure: built from what the app keeps of the
//! channel ([`TreeSources`]), so the nesting and every node's state are
//! tested on their own.
//!
//! # Invariants
//!
//! - Nodes are depth-first, a parent before its children, and siblings
//!   keep the channel's member order.
//! - System members (the merge runner, the supervisor) are never nodes:
//!   they serve the channel and stay in MEMBERS and QUEUE.
//! - With its coordinator listed, the coordinator is the one root and
//!   every other member is under it; without, each top member is a root.
//! - Archived members are nodes of their own list, never in the tree.

use super::merge::{merge_badges, MergeBadge};
use crate::events::{AgentSummary, ChannelSummary, FactoryStage, MergeQueueView, StepShare};
use crate::member_card::shown_title;
use std::collections::HashMap;

/// The permanent agent a lead is an instance of: an agent that runs
/// members of its own (the session's `LEAD_DEFINITION`).
pub const LEAD_DEFINITION: &str = "lead";

/// What a node does in the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Runs the channel
    Coordinator,
    /// Runs a part of the channel's work with members of its own
    Lead,
    /// Took a task from the coordinator or a lead
    Member,
    /// Started by a member for a piece of its task
    Subagent,
}

/// How a node stands now, the first that holds in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// Its last turn or its start failed
    Failed,
    /// A refused sign-in or a plan limit holds it, its work kept
    Held,
    /// Starting on its cloud machine
    Starting,
    /// Its turn waits for its machine, or Aura reconnects to it
    Waiting,
    /// Working on a turn
    Working,
    /// It reported its task finished
    Done,
    /// Waiting for work
    Idle,
    /// Moved to the archive once its task was done
    Archived,
}

/// What the app knows live of an agent, beyond its row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentLive {
    /// It runs a turn now (`App::agent_thinking`)
    pub working: bool,
    /// It runs in the cloud
    pub cloud: bool,
    /// Messages and commands waiting in its queue
    pub queued: usize,
    /// `(done, total)` over its todo list, when it has one
    pub todos: Option<(usize, usize)>,
}

/// One agent of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmNode {
    /// Hex id
    pub id: String,
    /// Its index in the channel's `members` (`archived_members` for an
    /// archived node)
    pub member: usize,
    pub role: Role,
    /// How deep it is in the tree: 0 for a root
    pub level: usize,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub code: Option<String>,
    /// The permanent agent it is an instance of, else its name
    pub who: String,
    /// The task it works on or last finished
    pub task: Option<String>,
    pub stage: Option<FactoryStage>,
    /// `(done, total)` steps of its plan or todos
    pub progress: Option<(usize, usize)>,
    /// The share of its plan's step under way, when `progress` is its
    /// plan's ([`crate::events::StepShare`])
    pub step: Option<StepShare>,
    pub cloud: bool,
    pub state: NodeState,
    pub queued: usize,
    pub merge: Option<MergeBadge>,
    /// Done, with nothing under it still working, failed or held: it
    /// folds under its parent's `N finished` row
    pub finished: bool,
}

impl SwarmNode {
    /// Whether it, or anything under it, still asks to be seen.
    const fn is_live(&self) -> bool {
        !matches!(
            self.state,
            NodeState::Done | NodeState::Idle | NodeState::Archived
        )
    }
}

/// The open channel's tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwarmTree {
    /// Depth-first, parents first
    pub nodes: Vec<SwarmNode>,
    /// The nodes at the top: the coordinator, or each top member when the
    /// coordinator isn't listed
    pub roots: Vec<usize>,
    /// The archived members, the newest last
    pub archived: Vec<SwarmNode>,
}

/// What the tree is built from.
pub struct TreeSources<'a> {
    pub channel: &'a ChannelSummary,
    pub queue: Option<&'a MergeQueueView>,
    /// Unix seconds, for how far a merge under test is
    pub now: i64,
    /// The hex id of the agent a merge entry's label names, when known
    pub agent_of: &'a dyn Fn(&str) -> Option<String>,
    /// What the app knows live of an agent
    pub live: &'a dyn Fn(&AgentSummary) -> AgentLive,
}

impl SwarmTree {
    /// The tree of `from`'s channel.
    #[must_use]
    pub fn build(from: &TreeSources<'_>) -> Self {
        let badges = from
            .queue
            .map(|queue| merge_badges(queue, from.now, from.agent_of))
            .unwrap_or_default();
        let mut tree = Self::default();
        let coordinator = &from.channel.coordinator_id;
        // The node of the nearest member above at each depth.
        let mut above: Vec<(usize, usize)> = Vec::new();
        let mut root: Option<usize> = None;
        for (index, member) in from.channel.members.iter().enumerate() {
            if member.system.is_some() {
                continue;
            }
            while above
                .last()
                .is_some_and(|&(depth, _)| depth >= member.depth)
            {
                above.pop();
            }
            let is_coordinator = member.id == *coordinator;
            let parent = if is_coordinator {
                None
            } else {
                above.last().map(|&(_, node)| node).or(root)
            };
            let at = tree.push(from, &badges, (index, member), parent, is_coordinator);
            if is_coordinator && root.is_none() {
                root = Some(at);
            } else {
                above.push((member.depth, at));
            }
        }
        tree.archived = archived_nodes(from, &badges);
        tree.mark_finished();
        tree
    }

    /// Add `member`, the channel's member `index`, under `parent`.
    fn push(
        &mut self,
        from: &TreeSources<'_>,
        badges: &HashMap<String, MergeBadge>,
        (index, member): (usize, &AgentSummary),
        parent: Option<usize>,
        is_coordinator: bool,
    ) -> usize {
        let at = self.nodes.len();
        let parent_node = parent.and_then(|parent| self.nodes.get(parent));
        let role = role_of(member, parent_node.map(|node| node.role), is_coordinator);
        let level = parent_node.map_or(0, |node| node.level + 1);
        let mut node = node_of(from, badges, (index, member), role);
        node.level = level;
        node.parent = parent;
        match parent.and_then(|parent| self.nodes.get_mut(parent)) {
            Some(parent) => parent.children.push(at),
            None => self.roots.push(at),
        }
        self.nodes.push(node);
        at
    }

    /// Mark each node finished that is done with nothing live under it.
    /// Children come after their parent, so going backwards sees every
    /// node's subtree before the node.
    fn mark_finished(&mut self) {
        let mut live_below = vec![false; self.nodes.len()];
        for at in (0..self.nodes.len()).rev() {
            let below = live_below[at];
            let node = &mut self.nodes[at];
            node.finished = node.state == NodeState::Done && !below;
            if let Some(parent) = node.parent {
                let live = node.is_live() || below;
                if let Some(slot) = live_below.get_mut(parent) {
                    *slot |= live;
                }
            }
        }
    }
}

/// What `member` does, under a parent of `parent` role.
fn role_of(member: &AgentSummary, parent: Option<Role>, is_coordinator: bool) -> Role {
    if is_coordinator {
        return Role::Coordinator;
    }
    if member.definition.as_deref() == Some(LEAD_DEFINITION) {
        return Role::Lead;
    }
    match parent {
        None | Some(Role::Coordinator | Role::Lead) => Role::Member,
        Some(Role::Member | Role::Subagent) => Role::Subagent,
    }
}

/// The node of `member`, not yet placed in the tree.
fn node_of(
    from: &TreeSources<'_>,
    badges: &HashMap<String, MergeBadge>,
    (index, member): (usize, &AgentSummary),
    role: Role,
) -> SwarmNode {
    let live = (from.live)(member);
    let (task, done) = shown_title(member).map_or((None, false), |(title, done)| {
        (Some(title.to_owned()), done)
    });
    let factory = member.factory;
    // A plan whose step under way has a share is counted by its steps,
    // so the share follows the count it belongs to.
    let plan_share = factory.and_then(|factory| factory.progress.zip(factory.step));
    SwarmNode {
        id: member.id.clone(),
        member: index,
        role,
        level: 0,
        parent: None,
        children: Vec::new(),
        code: member.code.clone().filter(|code| !code.trim().is_empty()),
        who: crate::app::channel_member_label(member).to_owned(),
        task,
        stage: factory
            .map(|factory| factory.stage)
            .or_else(|| member.plan_mode.then_some(FactoryStage::Planning)),
        progress: plan_share
            .map(|(progress, _)| progress)
            .or_else(|| live.todos.filter(|(_, total)| *total > 0))
            .or_else(|| factory.and_then(|factory| factory.progress)),
        step: plan_share.map(|(_, step)| step),
        cloud: live.cloud || member.cloud_machine,
        state: state_of(member, live.working, done),
        queued: live.queued,
        merge: badges.get(&member.id).cloned(),
        finished: false,
    }
}

/// How `member` stands ([`NodeState`]'s order).
fn state_of(member: &AgentSummary, working: bool, done: bool) -> NodeState {
    if member.error.is_some() {
        NodeState::Failed
    } else if member.waiting_for_sign_in || member.held_on_plan_limit {
        NodeState::Held
    } else if member.starting || member.start_step.is_some() {
        NodeState::Starting
    } else if member.waiting || member.reconnecting {
        NodeState::Waiting
    } else if working {
        NodeState::Working
    } else if done {
        NodeState::Done
    } else {
        NodeState::Idle
    }
}

/// The channel's archived members as nodes, the newest last.
fn archived_nodes(from: &TreeSources<'_>, badges: &HashMap<String, MergeBadge>) -> Vec<SwarmNode> {
    (from.channel.archived_members.iter().enumerate())
        .filter(|(_, member)| member.system.is_none())
        .map(|(index, member)| SwarmNode {
            state: NodeState::Archived,
            ..node_of(from, badges, (index, member), Role::Member)
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
