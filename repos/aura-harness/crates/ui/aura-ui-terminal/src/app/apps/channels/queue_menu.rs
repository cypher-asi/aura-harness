//! The right-click menu of a QUEUE entry: what can be done to it by hand
//! ([`entry_actions`]: queue again, let run, run next, cancel), then Open
//! agent when the app can open the agent that pushed it, and Open PR page
//! when it has a PR. The menu is the app's one context menu, so it looks
//! and works as every other row's; the entry stays lit under it.
//!
//! The menu keeps the merge's id, not its place, so a new queue arriving
//! while it is open leaves it on the same merge, or on none once that
//! merge is gone.

use super::queue::entry_actions;
use crate::app::context_menu::{MenuItem, MenuTarget, RowMenu};
use crate::app::days::DayRow;
use crate::app::App;
use crate::events::MergeEntryView;

impl App {
    /// A right click on QUEUE: highlight the entry under the pointer and
    /// give its menu. A day heading or the docked rows have none.
    pub(in crate::app) fn queue_menu_at(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        let (_, DayRow::Item(index)) = self.channel_queue_row_at(column, row)? else {
            return None;
        };
        let entry = self.open_channel_queue()?.entries.get(index)?;
        let id = entry.id.trim().to_string();
        if id.is_empty() {
            return None;
        }
        let items = self.queue_menu_items(entry);
        self.select_channel_queue(index);
        Some((MenuTarget::Merge(id), items))
    }

    /// What `entry`'s menu holds: its actions, then Open agent and Open
    /// PR page where they apply.
    fn queue_menu_items(&self, entry: &MergeEntryView) -> Vec<MenuItem> {
        let actions = entry_actions(entry).iter().copied();
        let agent = self.queue_entry_agent(entry).is_some();
        let pr = entry.pr.as_deref().is_some_and(|pr| !pr.trim().is_empty());
        actions
            .map(MenuItem::QueueAction)
            .chain(agent.then_some(MenuItem::OpenAgent))
            .chain(pr.then_some(MenuItem::OpenPage))
            .collect()
    }

    /// The id of the agent that pushed `entry`, when the app can open it.
    fn queue_entry_agent(&self, entry: &MergeEntryView) -> Option<String> {
        let label = entry.agent.as_deref()?.trim();
        self.agent_link_target(label)
    }

    /// The merge of the open channel's queue whose id is `id`.
    fn queue_entry(&self, id: &str) -> Option<&MergeEntryView> {
        let queue = self.open_channel_queue()?;
        queue.entries.iter().find(|entry| entry.id.trim() == id)
    }

    /// Run `item` of merge `id`'s menu: send its action, open its agent,
    /// or open its PR's page. Nothing for a merge the queue no longer has.
    pub(in crate::app) fn run_merge_item(&mut self, item: MenuItem, id: &str) {
        let Some(entry) = self.queue_entry(id) else {
            return;
        };
        match item {
            MenuItem::QueueAction(action) => {
                self.send_queue_action(action.action.to_string(), Some(id.to_string()));
            }
            MenuItem::OpenAgent => {
                if let Some(agent_id) = self.queue_entry_agent(entry) {
                    self.open_agent_link(&agent_id);
                }
            }
            MenuItem::OpenPage => {
                if let Some(url) = entry.pr.clone() {
                    self.open_link(url.trim());
                }
            }
            _ => {}
        }
    }

    /// The id of the merge whose menu is open, so its entry stays lit.
    #[must_use]
    pub(crate) fn queue_menu_entry(&self) -> Option<&str> {
        match self.context_menu().map(|menu| &menu.target) {
            Some(MenuTarget::Merge(id)) => Some(id),
            _ => None,
        }
    }
}
