//! Commands from the session, routed to the tabs they are for.
use super::{Tabs, MAX_HELD};
use aura_ui::events::{AgentSummary, ChannelCommand, UiCommand};

impl Tabs {
    /// Apply a command from the session to the tabs it is for.
    pub fn apply(&mut self, command: UiCommand) {
        match command {
            UiCommand::SetAgents(agents) => self.listed(agents),
            command => self.route(command),
        }
    }

    pub(super) fn route(&mut self, command: UiCommand) {
        match &mut self.unlisted {
            Some((_, held)) if held.len() < MAX_HELD => held.push(command),
            Some(_) => {
                self.release();
                self.deliver(command);
            }
            None => self.deliver(command),
        }
    }

    pub(super) fn deliver(&mut self, command: UiCommand) {
        if matches!(command, UiCommand::ForAgent { .. }) {
            self.deliver_for_agent(command);
            return;
        }
        match command {
            UiCommand::SetActiveAgent(agent) => self.active_reported(agent),
            UiCommand::SwitchFailed(agent) => self.switch_failed(agent),
            UiCommand::SetProcesses(processes) => {
                self.processes = processes;
                self.send_processes();
            }
            UiCommand::SetProjects(projects) => {
                self.projects = projects;
                self.place_projects();
                self.send_agents();
            }
            UiCommand::ProjectOpened(ref opened) => {
                if !opened.new {
                    self.opened_listed(&opened.project_id);
                }
                // The tab whose channel form asked for it selects it.
                self.broadcast(command);
            }
            // Each tab's GRAPH shows the flow of its own agent and ignores
            // the others'; so does its BENCH with sessions and estimates.
            // Every tab lists every benchmark.
            UiCommand::GraphUpsert { .. }
            | UiCommand::FlowLoad { .. }
            | UiCommand::FlowUpsert { .. }
            | UiCommand::BenchList { .. }
            | UiCommand::BenchUpsert(_)
            | UiCommand::BenchSessions { .. }
            | UiCommand::BenchEstimate { .. }
            | UiCommand::GrokLinkResult(_)
            | UiCommand::EndLink
            | UiCommand::SetAgentDefinitions(_)
            | UiCommand::SetProgrammedInstances(_)
            | UiCommand::SetArchivedAgents(_)
            | UiCommand::SetChannels(_)
            | UiCommand::SetModels { .. }
            | UiCommand::SetApiStatus { .. }
            | UiCommand::SetDbSync(_)
            | UiCommand::SetPhoneLink(_)
            | UiCommand::PowerProgress(_) => self.deliver_to_all(command),
            // Every tab's CHANNELS lists the repos being set up.
            UiCommand::Channel(ChannelCommand::RepoSetups(_)) => self.broadcast(command),
            other => self.deliver_to_active(other),
        }
    }

    /// A command addressed to an agent goes to the tab holding it.
    fn deliver_for_agent(&mut self, command: UiCommand) {
        let UiCommand::ForAgent {
            agent_id,
            command: inner,
        } = &command
        else {
            return;
        };
        if let UiCommand::SetMode(mode) = inner.as_ref() {
            // Lists sent on from this copy keep the agent's plan mark.
            if let Some(agent) = self.agents.iter_mut().find(|a| a.id == *agent_id) {
                agent.plan_mode = *mode == aura_ui_terminal::PermissionMode::Plan;
            }
        }
        match self.owner(agent_id) {
            Some(index) => {
                // A channel can show an agent whose project is elsewhere.
                // Its chat must reach both views, including the loading one.
                for (other, tab) in self.tabs.iter_mut().enumerate() {
                    if other != index
                        && tab.agent() == agent_id
                        && tab.tui.open_channel_id().is_some()
                    {
                        tab.tui.process_command(command.clone());
                    }
                }
                self.tabs[index].tui.process_command(command);
            }
            // Not listed yet: a tab's UI keeps it until it is.
            None => self.broadcast(command),
        }
    }

    /// The session reported `agent` as its active one.
    fn active_reported(&mut self, agent: String) {
        // An archived agent opened from the Archive, or a channel's
        // coordinator, is never in a list of `SetAgents`: waiting
        // for one would hold back its chat for good.
        if self.owner(&agent).is_some()
            || self.is_archived(&agent)
            || self.is_channel_member(&agent)
        {
            self.session_switched(agent);
        } else {
            // A new agent: the list that names it follows.
            self.unlisted = Some((agent, Vec::new()));
        }
    }

    fn switch_failed(&mut self, agent: String) {
        // The tab that switched to `agent` goes back; the session
        // still has the agent it had.
        if self.answered(&agent) {
            return;
        }
        let index = self.owner(&agent).unwrap_or_else(|| self.active_index());
        self.tabs[index]
            .tui
            .process_command(UiCommand::SwitchFailed(agent));
    }

    /// A list every tab shows whole, kept for tabs opened later.
    fn deliver_to_all(&mut self, command: UiCommand) {
        let slot = match command {
            UiCommand::SetAgentDefinitions(_) => Some(0),
            UiCommand::SetModels { .. } => Some(1),
            UiCommand::SetApiStatus { .. } => Some(2),
            UiCommand::SetArchivedAgents(_) => Some(3),
            UiCommand::SetChannels(_) => Some(4),
            UiCommand::SetDbSync(_) => Some(5),
            UiCommand::SetProgrammedInstances(_) => Some(6),
            UiCommand::SetPhoneLink(_) => Some(7),
            _ => None,
        };
        if let Some(slot) = slot {
            self.lists[slot] = Some(command.clone());
        }
        self.broadcast(command);
    }

    /// The session opened a project listed already, so no new one is
    /// coming to place: what a tab or `+` asked for is answered, and `+`
    /// brings the tab holding the project to the front.
    fn opened_listed(&mut self, project_id: &str) {
        self.asker = None;
        if !std::mem::take(&mut self.opening) {
            return;
        }
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.projects.iter().any(|id| id == project_id))
        {
            self.front = index;
        }
    }

    /// A command without an address goes to the tab of the active agent.
    fn deliver_to_active(&mut self, command: UiCommand) {
        if matches!(command, UiCommand::ShowError(_)) {
            // What a tab or `+` asked for may have failed; a later
            // project must not be taken for the answer.
            self.opening = false;
            self.asker = None;
        }
        let index = self.active_index();
        self.tabs[index].tui.process_command(command);
    }

    pub(super) fn broadcast(&mut self, command: UiCommand) {
        let Some((last, rest)) = self.tabs.split_last_mut() else {
            return;
        };
        for tab in rest {
            tab.tui.process_command(command.clone());
        }
        last.tui.process_command(command);
    }

    /// The session listed its agents: put new projects in a tab, show
    /// each tab its own, and pass on what waited for an agent to be named.
    pub(super) fn listed(&mut self, agents: Vec<AgentSummary>) {
        self.agents = agents;
        self.place_projects();
        self.send_agents();
        self.send_processes();
        self.release();
    }

    /// Stop waiting for the session to list the agent it switched to.
    pub(super) fn release(&mut self) {
        if let Some((agent, held)) = self.unlisted.take() {
            self.session_switched(agent);
            for command in held {
                self.route(command);
            }
        }
    }
}
