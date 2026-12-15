//! The menus of list rows that do more than a click does: a workflow, a
//! permanent agent and BENCH in the agents panel, a member and an INBOX
//! thread in the Kernel panel, and a process, a REPO row, a TASKS row,
//! a TRACE step and a QUEUE entry in the side panel. A right click on a
//! row highlights it and opens its menu there; each list says what its
//! row's menu holds (its `*_menu_at`) and runs what is picked.

use super::{ContextMenu, MenuItem, MenuTarget};
use crate::app::{AgentsTab, App, Pane, RecordsTab, SidePanelTab};
use ratatui::layout::Position;

/// A row's menu: what it was opened on, and its items.
pub(crate) type RowMenu = (MenuTarget, Vec<MenuItem>);

impl App {
    /// A right click on a list of `pane`: the menu of the row under the
    /// pointer, there, when the row has one. Returns whether a menu
    /// opened.
    pub(in crate::app) fn open_row_menu(&mut self, pane: Pane, column: u16, row: u16) -> bool {
        let menu = match pane {
            Pane::Agents => self.app_row_menu(column, row),
            Pane::Records => self.records_row_menu(column, row),
            Pane::Side => self.side_row_menu(column, row),
            Pane::Chat => None,
        };
        let Some((target, items)) = menu.filter(|(_, items)| !items.is_empty()) else {
            return false;
        };
        let disabled = self.running_move_items(&target, &items);
        let menu = ContextMenu::new(target, items, Position::new(column, row));
        self.context_menu = Some(menu.with_disabled(disabled));
        true
    }

    fn app_row_menu(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        match self.agents_tab() {
            AgentsTab::Roster => self.definition_menu_at(column, row),
            AgentsTab::Bench => self.bench_menu_at(column, row),
            AgentsTab::Workflows => self.workflow_menu_at(column, row),
            _ => None,
        }
    }

    fn records_row_menu(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        match self.records_tab() {
            RecordsTab::Members => self.member_menu_at(column, row),
            RecordsTab::Inbox => self.thread_menu_at(column, row),
            _ => None,
        }
    }

    fn side_row_menu(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        match self.side_tab() {
            SidePanelTab::Processes => self.process_menu_at(column, row),
            SidePanelTab::Repo => self.repo_menu_at(column, row),
            SidePanelTab::Tasks => self.task_menu_at(column, row),
            SidePanelTab::Trace => self.step_menu_at(column, row),
            SidePanelTab::ChannelQueue => self.queue_menu_at(column, row),
            SidePanelTab::ChannelMembers => self.channel_member_menu_at(column, row),
            _ => None,
        }
    }

    /// Run `item` of a list row's menu on what it was opened on.
    pub(super) fn run_list_item(&mut self, item: MenuItem, target: MenuTarget) {
        match (target, item) {
            (MenuTarget::Workflow(id), _) => self.run_workflow_item(item, &id),
            (MenuTarget::Definition(name), _) => self.run_definition_item(item, &name),
            (MenuTarget::Instance(code), _) => self.run_instance_item(item, &code),
            (MenuTarget::Bench, _) => self.run_bench_item(item),
            (MenuTarget::Member(id), MenuItem::OpenChat) => self.open_member_chat(&id),
            (MenuTarget::Thread(id), MenuItem::Fold) => self.toggle_thread(&id),
            (MenuTarget::Process(id), _) => self.run_process_item(item, &id),
            (MenuTarget::Repo(Some(url)), MenuItem::OpenPage) => self.open_link(&url),
            (MenuTarget::Repo(_), MenuItem::Reload) => self.request_repo(true),
            (MenuTarget::Task(row), _) => self.run_task_item(item, row),
            (MenuTarget::Merge(id), _) => self.run_merge_item(item, &id),
            (MenuTarget::AgentActions(id), MenuItem::AgentAction(action)) => {
                self.run_agent_action(action, &id);
            }
            (MenuTarget::Step { run_id, node_id }, MenuItem::OpenInGraph) => {
                self.open_step_in_graph(run_id, &node_id);
            }
            _ => {}
        }
    }
}
