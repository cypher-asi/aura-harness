//! The user's channel groups, such as "companies" or "personal": what
//! CHANNELS shows them as, and adding, renaming and removing them and
//! moving channels in and out.
//!
//! Groups are the user's way of laying the list out, as its order is, not
//! the session's: they are kept with the saved selection
//! (`LastSelection::channel_groups`) and nothing about them goes to the
//! session.
//!
//! ## Invariants
//!
//! - A channel is in one group at most; moving it to a group takes it out
//!   of any other.
//! - Names are trimmed, cut to `MAX_GROUP_NAME` characters, never empty,
//!   and no two groups share one, ignoring case.
//! - Ids (`g1`, `g2`, …) never change and are never reused while their
//!   group is kept: a new one is one past the highest.
//! - Removing a group leaves its channels alone; they become ungrouped.

use crate::app::last_selection::{clean_name, MAX_GROUPS};
use crate::app::ChannelGroup;

#[cfg(test)]
mod tests;

/// What a new group is called until the user names it.
const DEFAULT_NAME: &str = "New group";

/// Why a name was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum GroupNameError {
    #[error("A group needs a name")]
    Empty,
    #[error("There is already a group called {0}")]
    Taken(String),
    #[error("No more than {MAX_GROUPS} groups")]
    TooMany,
    #[error("That group is gone")]
    Unknown,
}

/// Every group, in the order the user put them: the order they were made
/// until one is dragged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ChannelGroups {
    groups: Vec<ChannelGroup>,
}

impl ChannelGroups {
    /// The groups a saved selection kept, already normalized.
    pub(crate) fn from_saved(groups: Vec<ChannelGroup>) -> Self {
        Self { groups }
    }

    /// Every group, in order, to save.
    pub(crate) fn as_slice(&self) -> &[ChannelGroup] {
        &self.groups
    }

    /// The group `id`.
    pub(crate) fn get(&self, id: &str) -> Option<&ChannelGroup> {
        self.groups.iter().find(|group| group.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut ChannelGroup> {
        self.groups.iter_mut().find(|group| group.id == id)
    }

    /// The id of the group channel `channel` is in, if any.
    pub(crate) fn group_of(&self, channel: &str) -> Option<&str> {
        self.groups
            .iter()
            .find(|group| group.channels.iter().any(|id| id == channel))
            .map(|group| group.id.as_str())
    }

    /// A name no group has yet: "New group", else "New group 2", …
    pub(crate) fn default_name(&self) -> String {
        (1..)
            .map(|n| match n {
                1 => DEFAULT_NAME.to_owned(),
                n => format!("{DEFAULT_NAME} {n}"),
            })
            .find(|name| self.taken_by_other(name, None).is_none())
            .unwrap_or_else(|| DEFAULT_NAME.to_owned())
    }

    /// Make a group called `name`, last, open and empty. Returns its id.
    pub(crate) fn add(&mut self, name: &str) -> Result<String, GroupNameError> {
        if self.groups.len() >= MAX_GROUPS {
            return Err(GroupNameError::TooMany);
        }
        let name = self.checked_name(name, None)?;
        let id = format!("g{}", self.highest_number() + 1);
        self.groups.push(ChannelGroup {
            id: id.clone(),
            name,
            channels: Vec::new(),
            folded: false,
        });
        Ok(id)
    }

    /// Call group `id` `name`.
    pub(crate) fn rename(&mut self, id: &str, name: &str) -> Result<(), GroupNameError> {
        if self.get(id).is_none() {
            return Err(GroupNameError::Unknown);
        }
        let name = self.checked_name(name, Some(id))?;
        if let Some(group) = self.get_mut(id) {
            group.name = name;
        }
        Ok(())
    }

    /// Remove group `id`; its channels become ungrouped. Returns whether
    /// there was one.
    pub(crate) fn remove(&mut self, id: &str) -> bool {
        let before = self.groups.len();
        self.groups.retain(|group| group.id != id);
        self.groups.len() != before
    }

    /// Put channel `channel` in group `to`, last, or in none. Returns
    /// whether anything changed; an unknown group changes nothing.
    pub(crate) fn move_channel(&mut self, channel: &str, to: Option<&str>) -> bool {
        if self.group_of(channel) == to {
            return false;
        }
        if to.is_some_and(|id| self.get(id).is_none()) {
            return false;
        }
        for group in &mut self.groups {
            group.channels.retain(|id| id != channel);
        }
        if let Some(group) = to.and_then(|id| self.get_mut(id)) {
            group.channels.push(channel.to_owned());
        }
        true
    }

    /// Fold group `id`'s heading over its channels, or open it.
    pub(crate) fn toggle_fold(&mut self, id: &str) {
        if let Some(group) = self.get_mut(id) {
            group.folded = !group.folded;
        }
    }

    /// Open group `id` over its channels, folded or not.
    pub(crate) fn open(&mut self, id: &str) {
        if let Some(group) = self.get_mut(id) {
            group.folded = false;
        }
    }

    /// Move group `id` into the place of group `to`: after it when it was
    /// below, before it when above. Returns `Some(true)` when it moved
    /// down, `Some(false)` up, and `None` when nothing moved: the same
    /// group, or one unknown.
    pub(crate) fn move_group(&mut self, id: &str, to: &str) -> Option<bool> {
        let from = self.groups.iter().position(|group| group.id == id)?;
        let at = self.groups.iter().position(|group| group.id == to)?;
        if from == at {
            return None;
        }
        let group = self.groups.remove(from);
        self.groups.insert(at, group);
        Some(from < at)
    }

    /// The id of the group just before group `id`, `None` for the first
    /// or an unknown one.
    pub(crate) fn previous(&self, id: &str) -> Option<&str> {
        let at = self.groups.iter().position(|group| group.id == id)?;
        let before = at.checked_sub(1)?;
        self.groups.get(before).map(|group| group.id.as_str())
    }

    /// The id of the first group, `None` with none.
    pub(crate) fn first(&self) -> Option<&str> {
        self.groups.first().map(|group| group.id.as_str())
    }

    /// `name` cleaned, unless it is empty or another group than `except`
    /// has it.
    fn checked_name(&self, name: &str, except: Option<&str>) -> Result<String, GroupNameError> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(GroupNameError::Empty);
        }
        match self.taken_by_other(&name, except) {
            Some(other) => Err(GroupNameError::Taken(other.name.clone())),
            None => Ok(name),
        }
    }

    /// The group other than `except` called `name`, ignoring case.
    fn taken_by_other(&self, name: &str, except: Option<&str>) -> Option<&ChannelGroup> {
        let wanted = name.to_lowercase();
        self.groups
            .iter()
            .filter(|group| Some(group.id.as_str()) != except)
            .find(|group| group.name.to_lowercase() == wanted)
    }

    /// The highest number of a `g<n>` id kept, 0 with none.
    fn highest_number(&self) -> u64 {
        self.groups
            .iter()
            .filter_map(|group| group.id.strip_prefix('g')?.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
    }
}
