//! Trees: groups of entries checked side by side on leaves, and the
//! groups that passed merged and checked again together at the root
//! before they land, when a repo's config asks for them (`leaves` above
//! 1). See `docs/merge-queue-runner.md` §7, "Trees".
//!
//! The queue runs in rounds. In one round, all at once:
//!
//! - every leaf checks a chain of its own entries on the target's tip: a
//!   new group, or half of a group that failed, to narrow it down;
//! - the root merges up to [`ROOT_GROUPS`] groups the leaves passed, in
//!   turn across the leaves, and checks the combination.
//!
//! When the root's check passes, all of it lands in one move. When it
//! fails, the tip after each group is checked, the groups before the
//! first failing one land, and that group goes back to its leaf, which
//! narrows it down while the root goes on with the others. An entry
//! narrowed down to itself runs on its own, as without a tree, and that
//! run lands it or fails it with its own report.
//!
//! [`assign`] picks each new entry's leaf by the folders it changes, so
//! entries that touch the same code meet in one leaf's chain and not at
//! the root; `forest` remembers each leaf's entries between rounds.
//!
//! ## Invariants
//!
//! - Only a checked tip lands: the root's, or one of its probes.
//! - A leaf never lands. What it passed is checked again, with the rest
//!   of the root's groups, on the target as it is then.
//! - A round fails no entry: only an entry run on its own fails.
//! - Between rounds every entry is back in its place in the queue; the
//!   forest only remembers what each was doing, so losing it (a restart)
//!   costs checks, never correctness.

use crate::entry::MergeEntry;
use crate::report::{Failure, Hold};
use crate::state::RunOutcome;

pub mod assign;
pub(crate) mod forest;
pub mod place;

pub use place::{PlaceAt, TreePlace};

/// Most leaves, whatever the config says: each checks on a worker of its
/// own, with its own worktree and build cache.
pub const MAX_LEAVES: usize = 8;
/// Leaves when the config sets none: one, which is no tree.
pub const DEFAULT_LEAVES: usize = 1;
/// Most groups the root merges and checks in one round.
pub const ROOT_GROUPS: usize = 8;
/// A leaf takes no new entries while this many it passed wait for the
/// root: what it would check now, the root couldn't take for a while,
/// and main would have moved past it.
pub const BACKLOG: usize = 16;

/// The leaf count a config's `leaves` value asks for: `None` is the
/// default, and anything else is kept between 1 (no tree) and
/// [`MAX_LEAVES`].
#[must_use]
pub fn leaf_count(set: Option<usize>) -> usize {
    set.unwrap_or(DEFAULT_LEAVES).clamp(1, MAX_LEAVES)
}

/// One round's work, every chain of it built on the target's tip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Round {
    /// The groups the root merges, in order, each passed by its leaf
    pub root: Vec<Vec<MergeEntry>>,
    /// The chain each busy leaf checks
    pub leaves: Vec<Vec<MergeEntry>>,
}

impl Round {
    /// Every entry of the round: the root's, then the leaves'.
    pub fn entries(&self) -> impl Iterator<Item = &MergeEntry> {
        self.root.iter().chain(&self.leaves).flatten()
    }

    /// Whether the round has nothing to do.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries().next().is_none()
    }
}

/// How a round ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundOutcome {
    /// What became of each of the root's groups, in [`Round::root`]'s order
    pub root: Vec<GroupFate>,
    /// How each leaf's chain did, in [`Round::leaves`]' order
    pub leaves: Vec<LeafFate>,
    /// Not the entries' fault: every entry of the round waits as it says
    pub held: Option<Hold>,
}

impl RoundOutcome {
    /// A round that judged nothing: every group waits for the root
    /// again, and every leaf's chain for its leaf.
    #[must_use]
    pub fn untested(round: &Round) -> Self {
        Self {
            root: vec![GroupFate::Waits; round.root.len()],
            leaves: round
                .leaves
                .iter()
                .map(|chain| LeafFate {
                    joined: chain.len(),
                    check: LeafCheck::Untested,
                })
                .collect(),
            held: None,
        }
    }

    /// The round ran into `hold`: nothing was judged.
    #[must_use]
    pub fn held(round: &Round, hold: Hold) -> Self {
        Self {
            held: Some(hold),
            ..Self::untested(round)
        }
    }
}

/// What became of one of the root's groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupFate {
    /// It landed: one [`RunOutcome::Merged`] per entry, in order
    Landed(Vec<RunOutcome>),
    /// The root's check failed at it: the groups before it passed
    Failed(Failure),
    /// An entry of it would not merge with the groups before it
    Conflicted,
    /// Not judged: it goes back to wait for the root
    Waits,
}

/// How one leaf's chain did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafFate {
    /// How many of its entries, from the front, joined the chain. The
    /// one after them could not (it conflicts, its commit is gone, it is
    /// on the target): it runs on its own.
    pub joined: usize,
    /// How the joined entries' check went
    pub check: LeafCheck,
}

/// How a leaf's check went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeafCheck {
    /// It passed: the joined entries wait for the root
    Passed,
    /// It failed: the leaf narrows the joined entries down
    Failed(Failure),
    /// Not judged
    Untested,
}
