//! What each leaf of a tree is doing between rounds ([`super`]): the
//! groups it passed, which wait for the root; the entries it was given
//! and hasn't checked; and a chain known to fail, which it narrows down
//! by halves. The processor plans each round from it and the entries it
//! claimed ([`Forest::plan`]), and tells it how the round went
//! ([`Forest::apply`]).
//!
//! ## Invariants
//!
//! - It holds entry ids only. Every round's entries are claimed afresh,
//!   and an id that wasn't claimed (it landed, failed, was removed or
//!   pushed again) is forgotten: the forest never runs what the queue
//!   no longer holds.
//! - An entry is in at most one place: a group waiting for the root, a
//!   leaf's waiting list, a leaf's failing chain, or alone.

use super::assign::{self, LeafLoad};
use super::{GroupFate, LeafCheck, Round, RoundOutcome, BACKLOG, ROOT_GROUPS};
use crate::entry::{EntryId, MergeEntry};
use crate::state::RunOutcome;
use std::collections::{HashMap, HashSet, VecDeque};

/// What a tree's leaves hold between rounds.
#[derive(Debug, Default)]
pub(crate) struct Forest {
    leaves: Vec<Leaf>,
    /// Entries narrowed down to themselves: each runs on its own next
    alone: Vec<EntryId>,
    /// The leaf the root takes a group from first
    turn: usize,
}

#[derive(Debug, Default)]
struct Leaf {
    /// Groups it passed, oldest first, waiting for the root
    ready: VecDeque<Vec<EntryId>>,
    /// Entries given to it and not checked yet, oldest first
    waiting: Vec<EntryId>,
    /// A chain known to fail, being narrowed down
    failing: Vec<EntryId>,
}

impl Leaf {
    fn passed(&self) -> usize {
        self.ready.iter().map(Vec::len).sum()
    }

    fn held(&self) -> usize {
        self.passed() + self.waiting.len() + self.failing.len()
    }

    fn ids(&self) -> impl Iterator<Item = &EntryId> {
        self.ready
            .iter()
            .flatten()
            .chain(&self.waiting)
            .chain(&self.failing)
    }

    fn retain(&mut self, keep: &impl Fn(&EntryId) -> bool) {
        for group in &mut self.ready {
            group.retain(keep);
        }
        self.ready.retain(|group| !group.is_empty());
        self.waiting.retain(keep);
        self.failing.retain(keep);
    }

    fn takes_new(&self) -> bool {
        self.failing.is_empty() && self.passed() < BACKLOG
    }
}

/// What a leaf's chain in a round was.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Job {
    /// Entries it hadn't checked
    Fresh,
    /// The front half of its failing chain; `rest` is the other half
    Probe { rest: Vec<EntryId> },
}

/// A round planned from the forest and the claimed entries.
#[derive(Debug, Default)]
pub(crate) struct Planned {
    /// What the integrator runs
    pub(crate) round: Round,
    /// Entries that run on their own after the round
    pub(crate) alone: Vec<MergeEntry>,
    /// Claimed entries in neither, with what each waits for
    pub(crate) idle: Vec<(EntryId, String)>,
    /// The leaf of each of the root's groups
    root: Vec<usize>,
    /// The leaf of each leaf chain, and what it was
    jobs: Vec<(usize, Job)>,
}

/// What a round changed, for the queue.
#[derive(Debug, Default)]
pub(crate) struct Applied {
    /// The entries that landed, with how
    pub(crate) landed: Vec<(EntryId, RunOutcome)>,
    /// Every other entry of the round, with what it waits for now
    pub(crate) notes: Vec<(EntryId, String)>,
}

impl Forest {
    /// How many entries the next round claims, with `leaves` leaves and
    /// groups of `group`: those the forest holds, and a new group for
    /// each leaf that can take one.
    pub(crate) fn wanted(&self, leaves: usize, group: usize) -> usize {
        let held: usize = self.leaves.iter().map(Leaf::held).sum();
        let room: usize = (0..leaves.max(1))
            .map(|k| match self.leaves.get(k) {
                Some(leaf) if !leaf.takes_new() => 0,
                Some(leaf) => group.saturating_sub(leaf.waiting.len()),
                None => group,
            })
            .sum();
        held + self.alone.len() + room
    }

    /// Plan a round of `claimed` (oldest first) on `leaves` leaves with
    /// groups of up to `group`.
    pub(crate) fn plan(&mut self, claimed: &[MergeEntry], leaves: usize, group: usize) -> Planned {
        self.leaves.resize_with(leaves.max(1), Leaf::default);
        let mut by_id: HashMap<EntryId, MergeEntry> = claimed
            .iter()
            .map(|entry| (entry.id.clone(), entry.clone()))
            .collect();
        let keep = |id: &EntryId| by_id.contains_key(id);
        for leaf in &mut self.leaves {
            leaf.retain(&keep);
        }
        self.alone.retain(keep);
        self.assign(claimed, &by_id, group);
        let mut planned = Planned {
            alone: take(&mut by_id, &std::mem::take(&mut self.alone)),
            ..Planned::default()
        };
        self.plan_root(&mut by_id, &mut planned);
        self.plan_leaves(&mut by_id, &mut planned, group);
        planned.idle = claimed
            .iter()
            .filter(|entry| by_id.contains_key(&entry.id))
            .map(|entry| (entry.id.clone(), self.waits_for(&entry.id)))
            .collect();
        planned
    }

    /// Give every claimed entry the forest doesn't hold to a leaf
    /// ([`assign::choose`]); one left without (every leaf backlogged)
    /// waits for the next round.
    fn assign(
        &mut self,
        claimed: &[MergeEntry],
        by_id: &HashMap<EntryId, MergeEntry>,
        group: usize,
    ) {
        let known: HashSet<EntryId> = self
            .leaves
            .iter()
            .flat_map(Leaf::ids)
            .chain(&self.alone)
            .cloned()
            .collect();
        let mut loads: Vec<LeafLoad> = self
            .leaves
            .iter()
            .map(|leaf| LeafLoad {
                entries: leaf.held(),
                areas: leaf
                    .ids()
                    .filter_map(|id| by_id.get(id))
                    .flat_map(|entry| assign::areas(&entry.files))
                    .collect(),
            })
            .collect();
        for entry in claimed.iter().filter(|entry| !known.contains(&entry.id)) {
            let areas = assign::areas(&entry.files);
            let open: Vec<LeafLoad> = loads
                .iter()
                .zip(&self.leaves)
                .map(|(load, leaf)| {
                    if leaf.takes_new() {
                        load.clone()
                    } else {
                        LeafLoad {
                            entries: BACKLOG,
                            ..LeafLoad::default()
                        }
                    }
                })
                .collect();
            let Some(k) = assign::choose(&areas, &open, group) else {
                continue;
            };
            if let (Some(leaf), Some(load)) = (self.leaves.get_mut(k), loads.get_mut(k)) {
                leaf.waiting.push(entry.id.clone());
                load.entries += 1;
                load.areas.extend(areas);
            }
        }
    }

    /// The root's groups: the oldest passed group of each leaf in turn,
    /// up to [`ROOT_GROUPS`].
    fn plan_root(&mut self, by_id: &mut HashMap<EntryId, MergeEntry>, planned: &mut Planned) {
        let count = self.leaves.len();
        let (mut k, mut idle) = (self.turn % count, 0);
        while planned.round.root.len() < ROOT_GROUPS && idle < count {
            match self
                .leaves
                .get_mut(k)
                .and_then(|leaf| leaf.ready.pop_front())
            {
                Some(ids) => {
                    planned.round.root.push(take(by_id, &ids));
                    planned.root.push(k);
                    idle = 0;
                }
                None => idle += 1,
            }
            k = (k + 1) % count;
        }
        self.turn = k;
    }

    /// Each leaf's chain: half of its failing chain, else a new group of
    /// up to `group` it was given, unless it is backlogged. A failing
    /// chain of one runs alone.
    fn plan_leaves(
        &mut self,
        by_id: &mut HashMap<EntryId, MergeEntry>,
        planned: &mut Planned,
        group: usize,
    ) {
        for (k, leaf) in self.leaves.iter_mut().enumerate() {
            if leaf.failing.len() == 1 {
                planned
                    .alone
                    .extend(take(by_id, &std::mem::take(&mut leaf.failing)));
            } else if leaf.failing.len() > 1 {
                let mut half = std::mem::take(&mut leaf.failing);
                let rest = half.split_off(half.len() / 2);
                planned.round.leaves.push(take(by_id, &half));
                planned.jobs.push((k, Job::Probe { rest }));
            } else if leaf.passed() < BACKLOG && !leaf.waiting.is_empty() {
                let count = group.clamp(1, leaf.waiting.len());
                let ids: Vec<EntryId> = leaf.waiting.drain(..count).collect();
                planned.round.leaves.push(take(by_id, &ids));
                planned.jobs.push((k, Job::Fresh));
            }
        }
    }

    /// Take in how `planned`'s round went; returns what the queue should
    /// record.
    pub(crate) fn apply(&mut self, planned: &Planned, outcome: &RoundOutcome) -> Applied {
        let mut applied = Applied::default();
        let mut back = Back::new(self.leaves.len());
        let chains = planned.round.leaves.iter().zip(&planned.jobs);
        for ((chain, (k, job)), fate) in chains.zip(&outcome.leaves) {
            self.leaf_ended(*k, job, &ids_of(chain), fate, &mut back);
        }
        let groups = planned.round.root.iter().zip(&planned.root);
        for ((group, k), fate) in groups.zip(&outcome.root) {
            let landed = self.group_ended(*k, ids_of(group), fate, &mut back);
            applied.landed.extend(landed);
        }
        let why = std::mem::take(&mut back.why);
        back.put(&mut self.leaves);
        let landed: HashSet<&EntryId> = applied.landed.iter().map(|(id, _)| id).collect();
        let alone: HashSet<&EntryId> = planned.alone.iter().map(|entry| &entry.id).collect();
        applied.notes = planned
            .round
            .entries()
            .filter(|entry| !landed.contains(&entry.id) && !alone.contains(&entry.id))
            .map(|entry| {
                let waits = self.waits_for(&entry.id);
                let note = match why.get(&entry.id) {
                    Some(why) => format!("{why}; {waits}"),
                    None => waits,
                };
                (entry.id.clone(), note)
            })
            .collect();
        applied
    }

    /// Take in what became of leaf `k`'s group of `ids` at the root;
    /// returns the entries of it that landed.
    fn group_ended(
        &mut self,
        k: usize,
        ids: Vec<EntryId>,
        fate: &GroupFate,
        back: &mut Back,
    ) -> Vec<(EntryId, RunOutcome)> {
        match fate {
            GroupFate::Landed(outcomes) => {
                let unlanded = ids.get(outcomes.len()..).unwrap_or_default().to_vec();
                back.waiting[k].extend(unlanded);
                return ids.into_iter().zip(outcomes.iter().cloned()).collect();
            }
            GroupFate::Failed(failure) => {
                let reason = first_line(&failure.reason);
                back.explain(
                    &ids,
                    &format!("its group failed the root's check ({reason})"),
                );
                match self.leaves.get_mut(k) {
                    Some(leaf) if leaf.failing.is_empty() => leaf.failing = ids,
                    _ => back.waiting[k].extend(ids),
                }
            }
            GroupFate::Conflicted => back.waiting[k].extend(ids),
            GroupFate::Waits => back.ready[k].push(ids),
        }
        Vec::new()
    }

    /// Take in how leaf `k`'s chain of `ids` did.
    fn leaf_ended(
        &mut self,
        k: usize,
        job: &Job,
        ids: &[EntryId],
        fate: &super::LeafFate,
        back: &mut Back,
    ) {
        let (tried, after) = ids.split_at(fate.joined.min(ids.len()));
        if let Some((first, later)) = after.split_first() {
            self.alone.push(first.clone());
            back.waiting[k].extend(later.iter().cloned());
        }
        let Some(leaf) = self.leaves.get_mut(k) else {
            return;
        };
        let rest = match job {
            Job::Probe { rest } => rest.clone(),
            Job::Fresh => Vec::new(),
        };
        match &fate.check {
            _ if tried.is_empty() => leaf.failing = rest,
            LeafCheck::Passed => {
                leaf.ready.push_back(tried.to_vec());
                leaf.failing = rest;
            }
            LeafCheck::Failed(failure) => {
                let reason = first_line(&failure.reason);
                back.explain(tried, &format!("its leaf's check failed ({reason})"));
                leaf.failing = tried.to_vec();
                back.waiting[k].extend(rest);
            }
            LeafCheck::Untested if matches!(job, Job::Fresh) => {
                back.waiting[k].extend(tried.to_vec());
            }
            LeafCheck::Untested => leaf.failing = [tried, &rest].concat(),
        }
    }

    /// What entry `id` waits for, in a few words.
    fn waits_for(&self, id: &EntryId) -> String {
        let Some(leaf) = self
            .leaves
            .iter()
            .find(|leaf| leaf.ids().any(|held| held == id))
        else {
            let waits = if self.alone.contains(id) {
                "runs on its own next"
            } else {
                "waits for a leaf with room"
            };
            return waits.to_string();
        };
        if leaf.ready.iter().flatten().any(|held| held == id) {
            "passed its leaf's check; waits for the root".to_string()
        } else if leaf.failing.contains(id) {
            "its leaf narrows its chain's failure down".to_string()
        } else {
            "waits for its leaf".to_string()
        }
    }
}

/// What goes back to the front of each leaf after a round, in order,
/// and why entries that failed a check wait.
struct Back {
    ready: Vec<Vec<Vec<EntryId>>>,
    waiting: Vec<Vec<EntryId>>,
    why: HashMap<EntryId, String>,
}

impl Back {
    fn new(leaves: usize) -> Self {
        Self {
            ready: vec![Vec::new(); leaves],
            waiting: vec![Vec::new(); leaves],
            why: HashMap::new(),
        }
    }

    fn explain(&mut self, ids: &[EntryId], why: &str) {
        for id in ids {
            self.why.insert(id.clone(), why.to_string());
        }
    }

    fn put(self, leaves: &mut [Leaf]) {
        for ((leaf, ready), waiting) in leaves.iter_mut().zip(self.ready).zip(self.waiting) {
            for group in ready.into_iter().rev() {
                leaf.ready.push_front(group);
            }
            leaf.waiting.splice(0..0, waiting);
        }
    }
}

/// The entries of `ids` taken out of `by_id`, in order.
fn take(by_id: &mut HashMap<EntryId, MergeEntry>, ids: &[EntryId]) -> Vec<MergeEntry> {
    ids.iter().filter_map(|id| by_id.remove(id)).collect()
}

fn ids_of(entries: &[MergeEntry]) -> Vec<EntryId> {
    entries.iter().map(|entry| entry.id.clone()).collect()
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

mod places;

#[cfg(test)]
mod tests;
