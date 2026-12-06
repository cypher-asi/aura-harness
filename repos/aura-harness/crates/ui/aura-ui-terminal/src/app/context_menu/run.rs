//! Running the item or submenu entry picked.

use super::{MenuItem, MenuTarget, SubmenuEntry, WorkspaceMove};
use crate::app::App;

impl App {
    /// Close the menu and run the highlighted entry of its submenu: ask
    /// the host to move the project it was opened on (or its agent's
    /// project) to that workspace, or ask for the integration's setting.
    pub(super) fn run_submenu_entry(&mut self) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(entry) = menu
            .submenu
            .and_then(|submenu| submenu.entries.into_iter().nth(submenu.selected))
        else {
            return;
        };
        match (entry, menu.target) {
            (SubmenuEntry::Vault(pick), target) => self.run_vault_pick(pick, &target),
            (SubmenuEntry::Channel(id), target) => self.send_to_channel(&target, id),
            (SubmenuEntry::Definition(name), MenuTarget::Canvas { at }) => {
                self.add_canvas_agent(&name, at);
            }
            (SubmenuEntry::Setting(key), MenuTarget::Integration(id)) => {
                self.ask_integration_setting(&id, &key);
            }
            (SubmenuEntry::Group(group), MenuTarget::Channel(id)) => {
                self.move_channel_to_group(&id, Some(&group));
            }
            (SubmenuEntry::NewGroup, MenuTarget::Channel(id)) => {
                self.new_channel_group(Some(&id));
            }
            (SubmenuEntry::Workspace(to), MenuTarget::Project(project)) => {
                self.pending.workspace_move = Some(WorkspaceMove { project, to });
            }
            (SubmenuEntry::Workspace(to), MenuTarget::Agent(id)) => {
                if let Some(project) = self.project_key_of_agent(&id) {
                    self.pending.workspace_move = Some(WorkspaceMove { project, to });
                }
            }
            _ => {}
        }
    }

    /// Run `item` of the open menu, as a click on it does.
    #[cfg(test)]
    pub(in crate::app) fn pick_menu_item(&mut self, item: MenuItem) {
        let menu = self.context_menu.as_mut();
        assert!(menu.is_some(), "no menu is open to pick {item:?} from");
        if let Some(menu) = menu {
            let at = menu.items.iter().position(|&listed| listed == item);
            assert!(at.is_some(), "no {item:?} in {:?}", menu.items);
            menu.selected = at.unwrap_or_default();
        }
        self.run_context_menu_item();
    }

    /// Close the menu and run its highlighted item on its target.
    pub(super) fn run_context_menu_item(&mut self) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(&item) = menu.items.get(menu.selected) else {
            return;
        };
        if menu.is_disabled(item) {
            self.context_menu = Some(menu);
            return;
        }
        match menu.target {
            MenuTarget::Archived(id) => {
                if item == MenuItem::Restore {
                    self.restore_agent(id);
                }
            }
            MenuTarget::Channel(id) => self.run_channel_item(item, id),
            MenuTarget::ChannelGroup(id) => self.run_group_item(item, &id),
            MenuTarget::ChannelList => {
                if item == MenuItem::NewGroup {
                    self.new_channel_group(None);
                }
            }
            MenuTarget::Project(key) => self.run_project_item(item, key),
            MenuTarget::Agent(id) => self.run_agent_item(item, id),
            MenuTarget::Integration(id) => self.run_integration_item(item, &id),
            MenuTarget::Text(target) => self.run_text_item(item, target),
            MenuTarget::Dock { row, copy } => self.run_dock_item(item, row, copy),
            target @ (MenuTarget::Sent { .. } | MenuTarget::PlanTodo { .. }) => {
                self.run_move_target_item(item, target);
            }
            target @ (MenuTarget::Vault | MenuTarget::VaultEntry(_)) => {
                self.run_vault_item(item, target);
            }
            MenuTarget::Placement(id) => self.run_placement_item(item, &id),
            target @ (MenuTarget::Canvas { .. }
            | MenuTarget::CanvasNode(_)
            | MenuTarget::CanvasEdge { .. }) => self.run_canvas_item(item, &target),
            MenuTarget::Dropdown(kind) => {
                self.run_dropdown_item(kind, menu.dropdown.as_ref(), item);
            }
            target => self.run_list_item(item, target),
        }
    }

    fn run_channel_item(&mut self, item: MenuItem, id: String) {
        match item {
            MenuItem::EditChannel => self.start_edit_channel(&id),
            MenuItem::ArchiveChannel => self.request_archive_channel(id),
            MenuItem::RemoveFromGroup => {
                self.move_channel_to_group(&id, None);
            }
            _ => {}
        }
    }

    fn run_project_item(&mut self, item: MenuItem, key: String) {
        match item {
            MenuItem::AddAgent => self.add_agent_to_project(&key),
            MenuItem::Fold => {
                if let Some(root) = self.project_root_of_key(&key) {
                    self.toggle_project(root);
                }
            }
            MenuItem::Info => self.show_project_info(&key),
            MenuItem::RemoveProject => self.request_remove_project(key),
            // MoveToWorkspace opens its submenu instead of running.
            _ => {}
        }
    }

    fn run_agent_item(&mut self, item: MenuItem, id: String) {
        let Some(index) = self.agents.iter().position(|agent| agent.id == id) else {
            return;
        };
        match item {
            MenuItem::Open => self.request_agent_switch(id),
            MenuItem::Fold => self.toggle_agent(index),
            MenuItem::Archive => self.archive_agent(id),
            MenuItem::RemoveProject => self.request_remove_project_of(&id),
            MenuItem::Restore => self.restore_agent(id),
            _ => {}
        }
    }
}
