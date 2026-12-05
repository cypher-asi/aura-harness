//! The SWARM tab's rows: the tree flattened as it shows, with what the
//! user folded. The channel's row first, then each root and what is
//! under it depth-first, each parent's active children before a
//! `N finished` row that folds the ones done, then the ARCHIVED heading
//! and, opened, the archived members.
//!
//! Finished groups and ARCHIVED start folded; a node with children starts
//! open.

use super::tree::SwarmTree;
use std::collections::HashSet;

/// One row of the SWARM tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwarmRow {
    /// The channel, over everything
    Channel,
    /// Node `0` of the tree
    Node(usize),
    /// The children of `parent` (the roots for `None`) that are finished,
    /// folded under one row
    Finished { parent: Option<usize>, count: usize },
    /// The archived members' heading
    ArchivedHeading { count: usize },
    /// Archived node `0`
    Archived(usize),
}

impl SwarmRow {
    /// How many screen rows it takes: an agent or the channel two (its
    /// name, then what it does), a fold row one.
    #[must_use]
    pub const fn span(self) -> usize {
        match self {
            Self::Channel | Self::Node(_) | Self::Archived(_) => 2,
            Self::Finished { .. } | Self::ArchivedHeading { .. } => 1,
        }
    }
}

/// What the user folded or opened on the tab, by agent id so it holds as
/// the tree is rebuilt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwarmFolds {
    /// Nodes folded over their children
    pub folded: HashSet<String>,
    /// Parents whose finished children are shown (`""` for the roots')
    pub finished_open: HashSet<String>,
    /// Whether the archived members are shown
    pub archived_open: bool,
}

impl SwarmFolds {
    /// The key of `parent`'s finished group.
    #[must_use]
    pub fn finished_key(tree: &SwarmTree, parent: Option<usize>) -> String {
        parent
            .and_then(|parent| tree.nodes.get(parent))
            .map(|node| node.id.clone())
            .unwrap_or_default()
    }
}

/// The rows `tree` shows with `folds`.
#[must_use]
pub fn visible_rows(tree: &SwarmTree, folds: &SwarmFolds) -> Vec<SwarmRow> {
    let mut rows = vec![SwarmRow::Channel];
    push_children(tree, folds, None, &tree.roots, &mut rows);
    if !tree.archived.is_empty() {
        rows.push(SwarmRow::ArchivedHeading {
            count: tree.archived.len(),
        });
        if folds.archived_open {
            rows.extend((0..tree.archived.len()).map(SwarmRow::Archived));
        }
    }
    rows
}

/// `children` of `parent`, the active ones first, then the finished
/// ones' row and, opened, those.
fn push_children(
    tree: &SwarmTree,
    folds: &SwarmFolds,
    parent: Option<usize>,
    children: &[usize],
    rows: &mut Vec<SwarmRow>,
) {
    let finished = |at: &&usize| tree.nodes.get(**at).is_some_and(|node| node.finished);
    for &at in children.iter().filter(|at| !finished(at)) {
        push_node(tree, folds, at, rows);
    }
    let done: Vec<usize> = children.iter().filter(finished).copied().collect();
    if done.is_empty() {
        return;
    }
    rows.push(SwarmRow::Finished {
        parent,
        count: done.len(),
    });
    if folds
        .finished_open
        .contains(&SwarmFolds::finished_key(tree, parent))
    {
        for at in done {
            push_node(tree, folds, at, rows);
        }
    }
}

/// Node `at`, then what is under it unless it is folded.
fn push_node(tree: &SwarmTree, folds: &SwarmFolds, at: usize, rows: &mut Vec<SwarmRow>) {
    let Some(node) = tree.nodes.get(at) else {
        return;
    };
    rows.push(SwarmRow::Node(at));
    if !folds.folded.contains(&node.id) {
        push_children(tree, folds, Some(at), &node.children, rows);
    }
}

#[cfg(test)]
mod tests;
