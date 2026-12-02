//! How the user laid CHANNELS out: its groups, kept with the saved
//! selection and, on the desktop, the same in every tab. Adding,
//! renaming and removing groups and moving channels in and out of them
//! go through here, which says why when a name is refused.

use super::groups::{ChannelGroups, GroupNameError};
use crate::app::last_selection::normalized_groups;
use crate::app::{App, ChannelGroup, NotificationType};

impl App {
    /// The user's channel groups, in the order they were made.
    #[must_use]
    pub fn channel_groups(&self) -> &[ChannelGroup] {
        self.channels.groups.as_slice()
    }

    /// Show CHANNELS with `groups`, as a restored selection or another
    /// tab says. Groups that break the rules (an empty name, a channel in
    /// two groups) are fixed as a saved file's are.
    pub fn set_channel_groups(&mut self, groups: Vec<ChannelGroup>) {
        self.channels.groups = ChannelGroups::from_saved(normalized_groups(groups));
        self.channels.arrange();
    }

    /// Make a group called "New group" (or "New group 2", …), last.
    /// Returns its id, or `None`, saying why, when there are too many.
    pub fn add_channel_group(&mut self) -> Option<String> {
        let name = self.channels.groups.default_name();
        let added = self.channels.groups.add(&name);
        self.channels.arrange();
        self.refuse_group_name(added)
    }

    /// Call group `id` `name`. An empty name or one another group has is
    /// refused, saying why. Returns whether it was renamed.
    pub fn rename_channel_group(&mut self, id: &str, name: &str) -> bool {
        let renamed = self.channels.groups.rename(id, name);
        self.refuse_group_name(renamed).is_some()
    }

    /// Remove group `id`. Its channels stay, ungrouped. Returns whether
    /// there was one.
    pub fn remove_channel_group(&mut self, id: &str) -> bool {
        let removed = self.channels.groups.remove(id);
        if self.channels.renaming.as_ref().is_some_and(|r| r.id == id) {
            self.channels.renaming = None;
        }
        self.channels.arrange();
        removed
    }

    /// Put channel `channel` in group `group`, or in none, last there.
    /// Returns whether it moved.
    pub fn move_channel_to_group(&mut self, channel: &str, group: Option<&str>) -> bool {
        if !self.channels.groups.move_channel(channel, group) {
            return false;
        }
        // Last in its new section: last in the whole order, which keeps
        // the rest where they were.
        let mut order: Vec<String> = (self.channels.list.iter())
            .map(|c| c.id.clone())
            .filter(|id| id != channel)
            .collect();
        order.push(channel.to_owned());
        self.set_channel_order(order);
        true
    }

    /// Fold group `id` over its channels, or open it.
    pub fn toggle_channel_group(&mut self, id: &str) {
        self.channels.groups.toggle_fold(id);
        self.channels.arrange();
    }

    /// What `result` held, or `None` after saying why it failed.
    fn refuse_group_name<T>(&mut self, result: Result<T, GroupNameError>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(why) => {
                self.notifications
                    .show(Some((why.to_string(), NotificationType::Warning)));
                None
            }
        }
    }
}
