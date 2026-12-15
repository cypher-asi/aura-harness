//! The menus of CHANNELS' groups: a group heading's ("Rename", "New
//! group", "Remove group"), a channel's "Move to group" with its submenu
//! of the other groups and a new one, and "Remove from group", and the
//! list's own ("New group") on its empty part or the search row's "+".
//!
//! A new group is named in place: it opens straight into renaming its
//! heading (see `apps::channels::rename`). Removing a group asks nothing,
//! since its channels stay, ungrouped, and only its name is lost.

use super::{ContextMenu, MenuItem, MenuTarget, SubmenuEntry};
use crate::app::{App, ChannelRow};
use ratatui::layout::Position;

impl App {
    /// A right click on the CHANNELS tab: the menu of the channel or the
    /// group heading under the pointer, else the list's own anywhere on
    /// its rows. Returns whether a menu opened.
    pub(in crate::app) fn open_channel_menu(&mut self, column: u16, row: u16) -> bool {
        let anchor = Position::new(column, row);
        let index = self.channel_row_at(column, row);
        match index.and_then(|index| self.channel_rows().get(index).cloned()) {
            Some(ChannelRow::Channel(_)) => match self.channel_menu_target_at(column, row) {
                Some(id) => self.open_menu_of_channel(id, column, row),
                None => false,
            },
            Some(ChannelRow::Group(id)) => {
                if let Some(index) = index {
                    self.select_channel_row(index);
                }
                let items = vec![MenuItem::Rename, MenuItem::NewGroup, MenuItem::RemoveGroup];
                let target = MenuTarget::ChannelGroup(id);
                self.context_menu = Some(ContextMenu::new(target, items, anchor));
                true
            }
            None | Some(ChannelRow::Setup(_)) if self.on_channel_list(column, row) => {
                let items = vec![MenuItem::NewGroup];
                self.context_menu = Some(ContextMenu::new(MenuTarget::ChannelList, items, anchor));
                true
            }
            None | Some(ChannelRow::Setup(_)) => false,
        }
    }

    /// Open channel `id`'s menu at `column`, `row`: edit it, move it to
    /// a group, take it out of its group when it is in one, archive it.
    pub(super) fn open_menu_of_channel(&mut self, id: String, column: u16, row: u16) -> bool {
        let grouped = self
            .channel_groups()
            .iter()
            .any(|g| g.channels.contains(&id));
        let mut items = vec![MenuItem::EditChannel, MenuItem::MoveToGroup];
        if grouped {
            items.push(MenuItem::RemoveFromGroup);
        }
        items.push(MenuItem::ArchiveChannel);
        let anchor = Position::new(column, row);
        self.context_menu = Some(ContextMenu::new(MenuTarget::Channel(id), items, anchor));
        true
    }

    /// What "Move to group" offers channel `id`: every group it is not
    /// in, then a new one.
    pub(super) fn group_entries(&self, id: &str) -> Vec<SubmenuEntry> {
        self.channel_groups()
            .iter()
            .filter(|group| !group.channels.iter().any(|channel| channel == id))
            .map(|group| SubmenuEntry::Group(group.id.clone()))
            .chain(std::iter::once(SubmenuEntry::NewGroup))
            .collect()
    }

    /// Run `item` of group `id`'s menu.
    pub(super) fn run_group_item(&mut self, item: MenuItem, id: &str) {
        match item {
            MenuItem::Rename => self.start_group_rename(id),
            MenuItem::NewGroup => self.new_channel_group(None),
            MenuItem::RemoveGroup => {
                self.remove_channel_group(id);
            }
            _ => {}
        }
    }

    /// Make a group, put channel `channel` in it when given, and start
    /// naming it in place.
    pub(super) fn new_channel_group(&mut self, channel: Option<&str>) {
        let Some(id) = self.add_channel_group() else {
            return;
        };
        if let Some(channel) = channel {
            self.move_channel_to_group(channel, Some(&id));
        }
        self.start_group_rename(&id);
    }
}
