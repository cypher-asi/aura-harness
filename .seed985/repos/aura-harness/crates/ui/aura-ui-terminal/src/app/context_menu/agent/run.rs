//! Running what the agent menu picked, and the `y` that Stop and Archive
//! wait for.

use super::AgentAction;
use crate::app::{App, NotificationType, SidePanelTab};
use crate::events::UiEvent;
use crate::host::{HostAction, PlacementView};
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    /// Run `action` of the menu opened on agent `id`. Stop and Archive
    /// ask for `y` first. Nothing for an agent the app no longer knows.
    pub(in crate::app) fn run_agent_action(&mut self, action: AgentAction, id: &str) {
        let Some(name) = self.agent_label(id) else {
            return;
        };
        if action.asks_first() {
            self.notifications.show(Some((
                format!("{} {name}? Press y to confirm", action.label()),
                NotificationType::Warning,
            )));
            self.pending.agent_action = Some((action, id.to_string()));
            return;
        }
        self.do_agent_action(action, id);
    }

    /// What the confirmation calls agent `id`: its code, else its name.
    fn agent_label(&self, id: &str) -> Option<String> {
        let (agent, _) = self.menu_agent(id)?;
        let code = agent.code.as_deref().filter(|code| !code.is_empty());
        Some(code.unwrap_or(&agent.name).to_string())
    }

    /// Resolve a Stop or Archive waiting on `y` with `key`. Returns
    /// `false` when nothing was waiting.
    pub(in crate::app) fn handle_pending_agent_action(&mut self, key: KeyEvent) -> bool {
        let Some((action, id)) = self.pending.agent_action.take() else {
            return false;
        };
        if matches!(key.code, KeyCode::Char('y' | 'Y')) {
            self.do_agent_action(action, &id);
        } else {
            self.notifications
                .show(Some(("Cancelled".to_string(), NotificationType::Warning)));
        }
        true
    }

    /// Do `action` to agent `id`, asked or confirmed.
    fn do_agent_action(&mut self, action: AgentAction, id: &str) {
        match action {
            AgentAction::OpenChat => self.open_menu_agent_chat(id),
            AgentAction::Stop => self.request_stop(id),
            AgentAction::Retry => {
                self.try_send_event(UiEvent::RetryAgent(id.to_string()));
            }
            AgentAction::Archive => self.archive_agent(id.to_string()),
            AgentAction::Unarchive => self.unarchive_menu_agent(id),
            AgentAction::PullChanges => self.request_host_action_of(id, HostAction::Pull),
            AgentAction::SleepMachine => self.request_host_action_of(id, HostAction::Sleep),
            AgentAction::WakeMachine => self.request_host_action_of(id, HostAction::Wake),
            AgentAction::ReplaceMachine => self.request_host_action_of(id, HostAction::Replace),
            AgentAction::DestroyMachine => self.request_host_action_of(id, HostAction::Destroy),
            AgentAction::RenewHubAccess => {
                self.request_host_action_of(id, HostAction::RenewHubAccess);
            }
            AgentAction::MachineStatus => self.show_side_tab(SidePanelTab::Host),
            AgentAction::RunHere => self.run_menu_agent_here(id),
        }
    }

    /// Put agent `id`'s chat on screen: a member of the open channel as
    /// its MEMBERS row does, any other agent as its code in the chat does.
    fn open_menu_agent_chat(&mut self, id: &str) {
        match self.channel_member_index(id) {
            Some(index) => self.open_channel_member(index),
            None => self.open_agent_link(id),
        }
    }

    /// Bring agent `id` back from the Archive. In a channel it stays on
    /// screen; elsewhere the projects list shows it, as the Archive's
    /// Unarchive does.
    fn unarchive_menu_agent(&mut self, id: &str) {
        if self.channel_app() {
            self.try_send_event(UiEvent::RestoreAgent(id.to_string()));
        } else {
            self.restore_agent(id.to_string());
        }
    }

    /// Bring agent `id` back to this machine: through the footer's switch
    /// for the agent on screen, which shows the move at once.
    fn run_menu_agent_here(&mut self, id: &str) {
        if id == self.active_agent_id {
            self.request_placement(PlacementView::Local);
            return;
        }
        self.try_send_event(UiEvent::SetPlacement {
            agent_id: id.to_string(),
            placement: PlacementView::Local,
        });
    }
}
