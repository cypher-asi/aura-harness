//! How the SWARM tab's slots move. Each time the swarm is laid out again
//! its slots are compared with where they were: a slot whose work moved
//! to another object (a merge from the runner to main, a failed one back
//! to its agent) glides there from where it was, over the shared fold
//! motion (`aura_ui::design::FoldMotion`, `FOLD` eased out). A merge seen
//! for the first time starts from the task its agent just finished, when
//! one left within [`HANDOFF`], else from its agent; a task seen for the
//! first time appears in place. Objects reflow at once.
//!
//! Every call is told the time, so tests run on fixed instants.
//!
//! # Invariants
//!
//! - The first layout after the tab opens moves nothing.
//! - A move ends exactly where the slot is laid out, and is dropped once
//!   its slot is no longer shown.

use super::layout::{SwarmLayout, SLOT_TOP};
use super::model::{ObjectKey, SwarmModel};
use super::slots::SlotKey;
use aura_ui::design::FoldMotion;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long after an agent's task slot left a merge of that agent's
/// takes the task's place as where it comes from.
pub const HANDOFF: Duration = Duration::from_secs(120);

/// A point on the canvas, in cells.
type Spot = (f32, f32);

/// A slot gliding from one place to another.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Move {
    from: Spot,
    to: Spot,
    motion: FoldMotion,
}

impl Move {
    fn at(&self, now: Instant) -> Spot {
        (
            self.motion.between(self.from.0, self.to.0, now),
            self.motion.between(self.from.1, self.to.1, now),
        )
    }
}

/// Where the slots were, and those on their way.
#[derive(Debug, Default)]
pub struct SlotMotion {
    /// Each slot the last layout showed: its object and where it was
    seen: HashMap<SlotKey, (ObjectKey, Spot)>,
    moves: HashMap<SlotKey, Move>,
    /// Where each agent's last task slot was when it left, and when
    departed: HashMap<String, (Spot, Instant)>,
    /// Whether a layout was seen since the tab opened
    primed: bool,
}

impl SlotMotion {
    /// Forget every place: the next layout moves nothing.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Take in a new layout of `model` at `now`, starting a move for each
    /// slot that changed objects.
    pub fn update(&mut self, model: &SwarmModel, layout: &SwarmLayout, now: Instant) {
        let next: HashMap<SlotKey, (ObjectKey, Spot, Option<String>)> = layout
            .slots
            .iter()
            .map(|placed| {
                let object = &model.objects[placed.object];
                let owner = object.slots[placed.index].owner.clone();
                let spot = (f32::from(placed.rect.x), f32::from(placed.rect.y));
                (placed.key.clone(), (object.key.clone(), spot, owner))
            })
            .collect();
        if self.primed {
            self.note_departures(&next, now);
            self.start_moves(&next, layout, now);
        }
        self.moves.retain(|key, _| next.contains_key(key));
        self.departed
            .retain(|_, (_, at)| now.saturating_duration_since(*at) < HANDOFF);
        self.seen = next
            .into_iter()
            .map(|(key, (object, spot, _))| (key, (object, spot)))
            .collect();
        self.primed = true;
    }

    /// Where slot `key` is drawn at `now`, laid out as in `layout`.
    #[must_use]
    pub fn slot_place(&self, key: &SlotKey, layout: &SwarmLayout, now: Instant) -> Option<Spot> {
        let placed = layout.slot(key)?;
        let to = (f32::from(placed.rect.x), f32::from(placed.rect.y));
        Some(match self.moves.get(key) {
            Some(glide) if glide.motion.running(now) => glide.at(now),
            _ => to,
        })
    }

    /// Whether any slot is still on its way at `now`.
    #[must_use]
    pub fn animating(&self, now: Instant) -> bool {
        self.moves.values().any(|glide| glide.motion.running(now))
    }

    /// Where `key`, last seen at `spot`, is drawn at `now`.
    fn current(&self, key: &SlotKey, spot: Spot, now: Instant) -> Spot {
        match self.moves.get(key) {
            Some(glide) if glide.motion.running(now) => glide.at(now),
            _ => spot,
        }
    }

    /// Remember where each task slot that left an agent was.
    fn note_departures(
        &mut self,
        next: &HashMap<SlotKey, (ObjectKey, Spot, Option<String>)>,
        now: Instant,
    ) {
        let gone: Vec<(String, Spot)> = self
            .seen
            .iter()
            .filter(|(key, _)| matches!(key, SlotKey::Task(_)) && !next.contains_key(*key))
            .filter_map(|(key, (object, spot))| match object {
                ObjectKey::Agent(id) => Some((id.clone(), self.current(key, *spot, now))),
                _ => None,
            })
            .collect();
        for (agent, spot) in gone {
            self.departed.insert(agent, (spot, now));
        }
    }

    fn start_moves(
        &mut self,
        next: &HashMap<SlotKey, (ObjectKey, Spot, Option<String>)>,
        layout: &SwarmLayout,
        now: Instant,
    ) {
        for (key, (object, to, owner)) in next {
            let from = match self.seen.get(key) {
                Some((was, spot)) if was != object => Some(self.current(key, *spot, now)),
                Some(_) => None,
                None => self.arrival(key, owner.as_deref(), layout),
            };
            match from {
                Some(from) if from != *to => {
                    let motion = FoldMotion::starting(now);
                    self.moves.insert(
                        key.clone(),
                        Move {
                            from,
                            to: *to,
                            motion,
                        },
                    );
                }
                Some(_) => {
                    self.moves.remove(key);
                }
                // Same object: a move under way still ends where it is now.
                None => {
                    if let Some(glide) = self.moves.get_mut(key) {
                        glide.to = *to;
                    }
                }
            }
        }
    }

    /// Where a merge seen for the first time comes from: its agent's task
    /// that just left, or its agent. A task comes from nowhere.
    fn arrival(
        &mut self,
        key: &SlotKey,
        owner: Option<&str>,
        layout: &SwarmLayout,
    ) -> Option<Spot> {
        let SlotKey::Entry(_) = key else {
            return None;
        };
        let owner = owner?;
        if let Some((spot, _)) = self.departed.remove(owner) {
            return Some(spot);
        }
        let rect = layout.rect_of(&ObjectKey::Agent(owner.to_string()))?;
        Some((f32::from(rect.x + 1), f32::from(rect.y + SLOT_TOP)))
    }
}

#[cfg(test)]
mod tests;
