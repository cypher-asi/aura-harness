//! Where the forest has each entry ([`crate::tree::place`]): while a
//! round runs ([`Planned::places`]) and between rounds
//! ([`Forest::place_of`]).

use super::{Forest, Job, Planned};
use crate::entry::EntryId;
use crate::tree::place::{PlaceAt, TreePlace};
use std::collections::HashSet;

impl Forest {
    /// Where entry `id` is between rounds: the structured twin of
    /// [`Forest::waits_for`].
    pub(crate) fn place_of(&self, id: &EntryId) -> TreePlace {
        for (k, leaf) in self.leaves.iter().enumerate() {
            let at = if leaf.ready.iter().flatten().any(|held| held == id) {
                PlaceAt::Passed
            } else if leaf.failing.contains(id) {
                PlaceAt::Narrowing
            } else if leaf.waiting.contains(id) {
                PlaceAt::Waiting
            } else {
                continue;
            };
            return TreePlace::on(k, at);
        }
        if self.alone.contains(id) {
            TreePlace::off(PlaceAt::Alone)
        } else {
            TreePlace::off(PlaceAt::Waiting)
        }
    }
}

impl Planned {
    /// Where each claimed entry is while the round runs: the root's
    /// groups at the root, each leaf's chain checked or narrowed down on
    /// its leaf (with the half of a failing chain that waits its turn),
    /// the entries that run alone after it, and the rest where `forest`
    /// holds them.
    pub(crate) fn places(&self, forest: &Forest) -> Vec<(EntryId, TreePlace)> {
        let mut places = Vec::new();
        for (group, k) in self.round.root.iter().zip(&self.root) {
            let place = TreePlace::on(*k, PlaceAt::Root);
            places.extend(group.iter().map(|entry| (entry.id.clone(), place)));
        }
        for (chain, (k, job)) in self.round.leaves.iter().zip(&self.jobs) {
            let (at, rest) = match job {
                Job::Fresh => (PlaceAt::Checking, &[][..]),
                Job::Probe { rest } => (PlaceAt::Narrowing, &rest[..]),
            };
            let place = TreePlace::on(*k, at);
            places.extend(chain.iter().map(|entry| (entry.id.clone(), place)));
            places.extend(rest.iter().map(|id| (id.clone(), place)));
        }
        let alone = TreePlace::off(PlaceAt::Alone);
        places.extend(self.alone.iter().map(|entry| (entry.id.clone(), alone)));
        let placed: HashSet<EntryId> = places.iter().map(|(id, _)| id.clone()).collect();
        let idle = self.idle.iter().filter(|(id, _)| !placed.contains(id));
        places.extend(idle.map(|(id, _)| (id.clone(), forest.place_of(id))));
        places
    }
}
