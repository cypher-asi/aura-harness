//! Clicking the SWARM tab's canvas: a slot, else the object under it,
//! opens that item over the chat panel. A merge (waiting, running,
//! landed or failed) opens its queue entry in full, the runner its panel,
//! as QUEUE and MEMBERS open them; a task, an agent, main and the
//! archived agents open the swarm's own view (`DetailView::Swarm`),
//! which unfolds over the shared fold motion. Esc or the close button
//! closes it, and SWARM is as it was left.
//!
//! A click hits a slot where it is laid out, not where it is drawn on
//! its way there: a slot moves for only `FOLD`.

use super::layout::SwarmLayout;
use super::model::ObjectKey;
use super::slots::SlotKey;
use crate::app::{App, DetailView};
use aura_ui::design::FoldMotion;
use std::time::Instant;

/// What a click on the swarm opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwarmItem {
    /// A task, by id
    Task(String),
    /// A merge of the queue, by entry id
    Entry(String),
    /// An agent, by hex id
    Agent(String),
    /// The merge runner
    Runner,
    /// The branch merges land on
    Main,
    /// The archived agents not shown on the canvas
    Archived,
}

/// The swarm's own view over the chat panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmDetail {
    pub item: SwarmItem,
    /// Its rows unfolding as it opens
    pub opened: FoldMotion,
}

impl SwarmDetail {
    /// How far it has unfolded at `now`, 0 to 1.
    #[must_use]
    pub fn unfolded(&self, now: Instant) -> f32 {
        self.opened.progress(now)
    }
}

impl SwarmLayout {
    /// What the swarm shows at canvas point `(x, y)`: a slot, else an
    /// object, else nothing.
    #[must_use]
    pub fn hit_at(&self, x: f32, y: f32) -> Option<SwarmItem> {
        if let Some(slot) = self.slot_at(x, y) {
            return Some(match &slot.key {
                SlotKey::Task(id) => SwarmItem::Task(id.clone()),
                SlotKey::Entry(id) => SwarmItem::Entry(id.clone()),
            });
        }
        let object = &self.objects[self.object_at(x, y)?];
        Some(match &object.key {
            ObjectKey::Main => SwarmItem::Main,
            ObjectKey::Runner => SwarmItem::Runner,
            ObjectKey::Agent(id) => SwarmItem::Agent(id.clone()),
            ObjectKey::MoreArchived => SwarmItem::Archived,
        })
    }
}

impl App {
    /// A click at canvas point `(x, y)` of the SWARM tab. Returns whether
    /// it was on something, which opens.
    pub(crate) fn click_swarm_at(&mut self, x: f32, y: f32) -> bool {
        let Some(item) = self.swarm.layout().hit_at(x, y) else {
            return false;
        };
        self.open_swarm_item(item);
        true
    }

    /// Open `item` over the chat panel.
    pub(crate) fn open_swarm_item(&mut self, item: SwarmItem) {
        match item {
            SwarmItem::Entry(id) => self.open_merge_entry(&id),
            SwarmItem::Runner => self.open_merge_runner(),
            item => {
                let opened = FoldMotion::starting(self.frame_now());
                self.open_detail(DetailView::Swarm(Box::new(SwarmDetail { item, opened })));
            }
        }
    }

    /// The swarm's view over the chat panel, if it is open.
    #[must_use]
    pub fn swarm_detail(&self) -> Option<&SwarmDetail> {
        match self.detail_view() {
            Some(DetailView::Swarm(detail)) => Some(detail),
            _ => None,
        }
    }

    /// Whether the swarm's view over the chat is still unfolding.
    #[must_use]
    pub(crate) fn swarm_detail_opening(&self) -> bool {
        self.swarm_detail()
            .is_some_and(|detail| detail.opened.running(self.frame_now()))
    }
}

#[cfg(test)]
mod tests;
