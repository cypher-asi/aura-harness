//! Opening the menu, and what its items read.

use super::{ContextMenu, MenuItem, MenuTarget, Submenu};
use crate::app::{App, ProjectListRow, SidePanelTab};
use crate::events::IntegrationState;
use crate::host::PlacementView;
use ratatui::layout::{Position, Rect};

impl App {
    /// The open context menu, if any.
    pub(crate) const fn context_menu(&self) -> Option<&ContextMenu> {
        self.context_menu.as_ref()
    }

    /// Close the open context menu, as a press elsewhere does, for a
    /// front end that takes the press itself. Returns whether one was
    /// open.
    pub fn close_context_menu(&mut self) -> bool {
        let open = self.context_menu.take().is_some();
        self.ticks.redraw |= open;
        open
    }

    /// Record where the context menu was drawn this frame.
    pub(crate) fn set_context_menu_area(&mut self, area: Rect) {
        if let Some(menu) = self.context_menu.as_mut() {
            menu.area = Some(area);
        }
    }

    /// Where the open menus were drawn last frame, for a front end that
    /// paints them itself: the power menu, then the right-click menu and
    /// its submenu.
    #[must_use]
    pub fn context_menu_areas(&self) -> Vec<Rect> {
        let power = self.power_menu_area();
        let Some(menu) = self
            .context_menu
            .as_ref()
            .filter(|_| self.context_menu_allowed())
        else {
            return power.into_iter().collect();
        };
        let submenu = menu.submenu.as_ref().and_then(|submenu| submenu.area);
        power.into_iter().chain(menu.area).chain(submenu).collect()
    }

    /// Record where the context menu's submenu was drawn this frame.
    pub(crate) fn set_context_submenu_area(&mut self, area: Rect) {
        if let Some(submenu) = self.context_menu.as_mut().and_then(|m| m.submenu.as_mut()) {
            submenu.area = Some(area);
        }
    }
    /// What an item reads, for the target it was opened on.
    pub(crate) fn menu_label(&self, menu: &ContextMenu, item: MenuItem) -> &'static str {
        match item {
            MenuItem::SendToChannel => "Send to channel",
            item if menu.target.is_dock() => super::dock::label(item),
            MenuItem::AddAgent | MenuItem::AddNode => "Add agent",
            MenuItem::Info => "Project info",
            MenuItem::Fold if self.menu_target_folded(&menu.target) => "Expand",
            MenuItem::Fold => "Collapse",
            MenuItem::Open => "Open",
            MenuItem::Archive => "Archive",
            MenuItem::MoveToWorkspace => "Move to workspace",
            MenuItem::RemoveProject => "Remove project",
            MenuItem::Restore => "Unarchive",
            MenuItem::EditChannel => "Edit channel",
            MenuItem::ArchiveChannel => "Archive channel",
            MenuItem::MoveToGroup => "Move to group",
            MenuItem::RemoveFromGroup => "Remove from group",
            MenuItem::NewGroup => "New group",
            MenuItem::RemoveGroup => "Remove group",
            MenuItem::Connect => "Connect",
            MenuItem::Settings => "Settings",
            MenuItem::Test => "Test",
            MenuItem::Disconnect => "Disconnect",
            MenuItem::Rename => "Rename",
            MenuItem::Duplicate => "Duplicate",
            MenuItem::Enable if self.menu_target_enabled(&menu.target) => "Turn off",
            MenuItem::Enable => "Turn on",
            MenuItem::RunNow => "Run now",
            MenuItem::Delete => "Delete",
            MenuItem::Start => "Start",
            MenuItem::Edit => "Edit",
            MenuItem::Reload => "Reload",
            MenuItem::StopBench => "Stop benchmark",
            MenuItem::Stop => "Stop",
            MenuItem::OpenAgent => "Open agent",
            MenuItem::ShowLog => "Show log",
            MenuItem::Kill => "Kill",
            MenuItem::OpenPage => "Open PR page",
            MenuItem::OpenCommitPage => "Open commit page",
            MenuItem::OpenPlan => "Open plan",
            MenuItem::GoToTask => "Go to task",
            MenuItem::OpenInGraph => "Open in graph",
            MenuItem::OpenChat => "Open chat",
            MenuItem::RunLocal => "Run on this machine",
            MenuItem::RunCloud => "Run in the cloud",
            MenuItem::RunnerStatus => "Runner status",
            MenuItem::QueueAction(action) => action.label,
            MenuItem::AgentAction(action) => action.label(),
            item => vault_or_text_label(item),
        }
    }

    /// What an item says beside its label: `current` on the placement
    /// item for where the agent, or the merge runner, runs now, else
    /// nothing.
    pub(crate) fn menu_detail(&self, menu: &ContextMenu, item: MenuItem) -> &'static str {
        let here = match item {
            MenuItem::RunLocal => PlacementView::Local,
            MenuItem::RunCloud => PlacementView::Cloud,
            _ if matches!(menu.target, MenuTarget::Placement(_)) => return "",
            _ => return self.move_detail(menu, item),
        };
        let now = match &menu.target {
            MenuTarget::Placement(id) => self.placement_of(id),
            MenuTarget::Instance(code) => match self.programmed_instance(code) {
                Some(instance) => crate::app::apps::programmed::placement_of(instance),
                None => return "",
            },
            _ => return self.move_detail(menu, item),
        };
        if now == here {
            "  current"
        } else {
            ""
        }
    }

    /// Whether what the menu was opened on is folded, so Fold unfolds it.
    fn menu_target_folded(&self, target: &MenuTarget) -> bool {
        match target {
            MenuTarget::Project(id) => self.project_list.collapsed_projects.contains(id),
            MenuTarget::Agent(id) => self.project_list.collapsed_agents.contains(id),
            MenuTarget::Thread(id) => !self.thread_unfolded(id),
            _ => false,
        }
    }

    /// Whether the workflow the menu was opened on is on.
    fn menu_target_enabled(&self, target: &MenuTarget) -> bool {
        let MenuTarget::Workflow(id) = target else {
            return false;
        };
        self.workflow(id).is_some_and(|workflow| workflow.enabled)
    }
    /// A right click on the PROJECTS list: highlight the project or agent
    /// under the pointer and open its menu there. Returns whether a menu
    /// opened.
    pub(in crate::app) fn open_project_menu(&mut self, column: u16, row: u16) -> bool {
        let Some(index) = self.project_row_at(column, row) else {
            return false;
        };
        let (target, items) = match self.project_rows().get(index).copied() {
            Some(ProjectListRow::Project { root, .. }) => (
                MenuTarget::Project(self.agents[root].project_key().to_string()),
                vec![
                    MenuItem::AddAgent,
                    MenuItem::Info,
                    MenuItem::Fold,
                    MenuItem::RemoveProject,
                ],
            ),
            Some(row @ ProjectListRow::EmptyProject { .. }) => {
                let Some(key) = self.header_key(row) else {
                    return false;
                };
                (
                    MenuTarget::Project(key),
                    vec![MenuItem::AddAgent, MenuItem::Info, MenuItem::RemoveProject],
                )
            }
            Some(ProjectListRow::Agent { index }) => {
                let items = if self.agent_has_spawns(index) {
                    vec![
                        MenuItem::Open,
                        MenuItem::Fold,
                        MenuItem::Archive,
                        MenuItem::RemoveProject,
                    ]
                } else {
                    vec![MenuItem::Open, MenuItem::Archive, MenuItem::RemoveProject]
                };
                (MenuTarget::Agent(self.agents[index].id.clone()), items)
            }
            _ => return false,
        };
        let items = self.with_workspace_item(&target, items);
        self.project_list.selected = index;
        self.panels
            .wheel
            .release(crate::app::wheel_views::WheelList::Projects);
        self.context_menu = Some(ContextMenu::new(target, items, Position::new(column, row)));
        true
    }

    /// A right click on an Archive row: highlight it and offer to bring
    /// it back.
    pub(in crate::app) fn open_archive_menu(&mut self, column: u16, row: u16) -> bool {
        let Some(index) = self.archived_row_at(column, row) else {
            return false;
        };
        let Some(id) = self.archived.items.get(index).map(|a| a.id.clone()) else {
            return false;
        };
        self.select_archived_row(index);
        self.context_menu = Some(ContextMenu::new(
            MenuTarget::Archived(id),
            vec![MenuItem::Restore],
            Position::new(column, row),
        ));
        true
    }

    /// A right click on the side panel's INFO tab of the open channel:
    /// the open channel's menu, there. Returns whether a menu opened.
    pub(in crate::app) fn open_channel_side_menu(&mut self, column: u16, row: u16) -> bool {
        if self.side_tab() != SidePanelTab::ChannelInfo {
            return false;
        }
        let Some(id) = self.open_channel().map(|channel| channel.id.clone()) else {
            return false;
        };
        self.context_menu = None;
        self.open_menu_of_channel(id, column, row)
    }

    /// Highlight integration `index` and open its menu at `anchor`: what
    /// can be done with it. Connect needs a key or a sign-in to offer,
    /// Settings a setting, and Disconnect something connected or stored.
    /// Returns whether a menu opened.
    pub(in crate::app) fn open_integration_menu(&mut self, index: usize, anchor: Position) -> bool {
        let Some(view) = self.integrations().get(index) else {
            return false;
        };
        // A row still being checked is not known to be connected; its
        // stored key, once checked, offers Disconnect.
        let connected = view.stored
            || !matches!(
                view.state,
                IntegrationState::NotConnected | IntegrationState::Checking
            );
        let offered = [
            (
                MenuItem::Connect,
                view.takes_key.is_some() || view.takes_login.is_some() || view.login.is_some(),
            ),
            (MenuItem::Settings, !view.config.is_empty()),
            (MenuItem::Test, true),
            (MenuItem::Disconnect, connected),
        ];
        let items = offered
            .into_iter()
            .filter_map(|(item, offer)| offer.then_some(item))
            .collect();
        let target = MenuTarget::Integration(view.id.clone());
        self.select_integration(index);
        self.context_menu = Some(ContextMenu::new(target, items, anchor));
        true
    }

    /// Open the submenu beside the highlighted item, if that item has
    /// one, it isn't open yet and it would list something.
    pub(super) fn open_submenu(&mut self) {
        let entries = match self.context_menu.as_ref() {
            Some(menu) => self.submenu_entries(menu),
            None => return,
        };
        let Some(menu) = self.context_menu.as_mut() else {
            return;
        };
        if menu.submenu.is_none() && menu.highlights_submenu_item() && !entries.is_empty() {
            menu.submenu = Some(Submenu {
                entries,
                selected: 0,
                area: None,
            });
        }
    }
}

/// What an item of the vault's menus, or of the text menu, reads.
const fn vault_or_text_label(item: MenuItem) -> &'static str {
    match item {
        MenuItem::VaultAdd => "Add",
        MenuItem::VaultRotate => "Rotate",
        MenuItem::VaultAccess => "Access",
        MenuItem::VaultCloud => "Cloud delivery",
        MenuItem::VaultAudit => "Audit",
        MenuItem::VaultCopy => "Copy value",
        MenuItem::VaultRekey => "Rekey vault",
        MenuItem::VaultBack => "Back to integrations",
        _ => super::text::label(item),
    }
}
