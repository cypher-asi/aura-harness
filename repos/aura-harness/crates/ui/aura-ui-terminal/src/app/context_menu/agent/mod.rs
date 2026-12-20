//! The menu of an agent: what a right click on a channel member's row in
//! MEMBERS, on the bar over an agent's chat, or on an agent's code or
//! avatar in a chat offers to do to that agent.
//!
//! The items are the [`AgentAction`]s that apply to the agent as the app
//! last heard of it ([`AgentFacts`]); the rest are left out, not drawn
//! faint. Each runs an operation the app has: `Cancel` for Stop,
//! `ArchiveAgent` and `RestoreAgent`, `RetryAgent` for a held agent (a
//! coordinator's `manage_members` retry, on the same once-per-10-minutes
//! limit), a `HostAction` on the agent's own cloud machine, and
//! `SetPlacement` to bring it back to this machine. A coordinator in the
//! cloud also offers Renew cloud hub access (`HostAction::RenewHubAccess`),
//! which renews the user's cloud hub's grant, not the agent's machine.
//!
//! Stop asks for `y` first, as archiving a channel does. Archive runs at
//! once: the app saves the agent's work first and says what it couldn't
//! save, and an archived agent can be brought back.
//! Destroy machine and Replace machine ask twice in the agent's chat, the
//! app's own confirmation: Destroy names the work it would lose; Replace
//! (a coordinator's `cloud_replace`) says what it does, then refuses a
//! machine holding uncommitted files or unpushed commits and lists them.
//! The menu keeps the agent's id, not a row, so the lists may change
//! under it.
//!
//! Retry and Replace are UI events like the others, routed by the app's
//! `ui_events` to the same code the coordinator's tools run: Retry as
//! `UiEvent::RetryAgent` (a roster event, beside archive and restore),
//! Replace as `HostAction::Replace` through `UiEvent::HostAction`, with
//! the machine's other commands.

mod places;
mod run;
#[cfg(test)]
mod tests;

use super::lists::RowMenu;
use super::{MenuItem, MenuTarget};
use crate::app::{App, AppState};
use crate::events::AgentSummary;
use crate::host::PlacementView;

/// Something the agent menu does to an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentAction {
    /// Put the agent's chat on screen
    OpenChat,
    /// Stop the turn it is on, or its start
    Stop,
    /// Let its hold go now: a plan limit, a refused sign-in, a failed
    /// turn or start
    Retry,
    /// Move it, and the agents under it, to the Archive
    Archive,
    /// Bring it back from the Archive
    Unarchive,
    /// Pull its cloud machine's changes into the project
    PullChanges,
    /// Put its cloud machine to sleep
    SleepMachine,
    /// Wake its cloud machine
    WakeMachine,
    /// Show its machine on the HOST side tab
    MachineStatus,
    /// Bring it back from its cloud machine to this one
    RunHere,
    /// Destroy its cloud machine and start it on a fresh one, after the
    /// app's own confirmation
    ReplaceMachine,
    /// Destroy its cloud machine, after the app's own confirmation
    DestroyMachine,
    /// A coordinator in the cloud: renew the user's cloud hub's access
    /// (its grant's scopes, `hub:github`) with this device's sign-in
    RenewHubAccess,
}

impl AgentAction {
    /// What its item reads.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::OpenChat => "Open chat",
            Self::Stop => "Stop",
            Self::Retry => "Retry",
            Self::Archive => "Archive",
            Self::Unarchive => "Unarchive",
            Self::PullChanges => "Pull changes",
            Self::SleepMachine => "Sleep machine",
            Self::WakeMachine => "Wake machine",
            Self::MachineStatus => "Machine status",
            Self::RunHere => "Run on this machine",
            Self::ReplaceMachine => "Replace machine",
            Self::DestroyMachine => "Destroy machine",
            Self::RenewHubAccess => "Renew cloud hub access",
        }
    }

    /// Whether it waits for `y` before it runs. Archive doesn't: it
    /// never needs the user twice.
    pub(crate) const fn asks_first(self) -> bool {
        matches!(self, Self::Stop)
    }
}

/// The agent's cloud machine, when it runs on one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CloudFacts {
    /// Whether the user signed in here placed it: only they may manage it
    pub(crate) own: bool,
    /// Whether the machine is asleep
    pub(crate) asleep: bool,
}

/// What the agent menu reads of an agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct AgentFacts {
    /// Whether it is in the Archive
    pub(crate) archived: bool,
    /// Whether it works now: a turn, a command, its start or a reconnect
    pub(crate) busy: bool,
    /// Whether the app holds it to try again later
    pub(crate) held: bool,
    /// Whether it coordinates a channel, which archiving would leave
    /// without one
    pub(crate) coordinator: bool,
    /// Whether its chat is on screen
    pub(crate) on_screen: bool,
    /// Whether the HOST side tab can show here: not in the channels app
    pub(crate) host_tab_here: bool,
    /// Its cloud machine, when it runs on one
    pub(crate) cloud: Option<CloudFacts>,
}

/// The actions that apply to an agent with `facts`, in menu order.
pub(crate) fn agent_actions(facts: &AgentFacts) -> Vec<AgentAction> {
    let mut actions = Vec::new();
    if !facts.on_screen {
        actions.push(AgentAction::OpenChat);
    }
    if facts.archived {
        actions.push(AgentAction::Unarchive);
        return actions;
    }
    let foreign = facts.cloud.is_some_and(|cloud| !cloud.own);
    // A start may already be queued while the last roster still says idle.
    if facts.busy || !foreign {
        actions.push(AgentAction::Stop);
    }
    if facts.held {
        actions.push(AgentAction::Retry);
    }
    if !facts.coordinator && !foreign {
        actions.push(AgentAction::Archive);
    }
    if let Some(cloud) = facts.cloud.filter(|cloud| cloud.own) {
        actions.extend(machine_actions(facts, cloud));
        // Flipping a coordinator to the cloud is what made the user's
        // cloud hub, so its menu is where the hub's access is renewed.
        if facts.coordinator {
            actions.push(AgentAction::RenewHubAccess);
        }
    }
    actions
}

/// The commands of the agent's own cloud machine.
fn machine_actions(facts: &AgentFacts, cloud: CloudFacts) -> Vec<AgentAction> {
    let wake_or_sleep = if cloud.asleep {
        AgentAction::WakeMachine
    } else {
        AgentAction::SleepMachine
    };
    let status = facts.on_screen && facts.host_tab_here;
    [AgentAction::PullChanges, wake_or_sleep]
        .into_iter()
        .chain(status.then_some(AgentAction::MachineStatus))
        .chain((!facts.busy).then_some(AgentAction::RunHere))
        .chain((!facts.busy).then_some(AgentAction::ReplaceMachine))
        .chain([AgentAction::DestroyMachine])
        .collect()
}

impl App {
    /// The agent `id`, wherever the app has it, and whether it is
    /// archived: listed, a channel's member, in the Archive or among a
    /// channel's archived members. A programmed agent's row is no agent.
    pub(in crate::app) fn menu_agent(&self, id: &str) -> Option<(&AgentSummary, bool)> {
        let channels = self.channels();
        let listed = (self.agents.iter())
            .chain(channels.iter().flat_map(|channel| channel.members.iter()))
            .find(|agent| agent.id == id);
        let found = match listed {
            Some(agent) => (agent, agent.archived_at_ms.is_some()),
            None => {
                let archived = (self.archived.items.iter())
                    .chain(channels.iter().flat_map(|c| c.archived_members.iter()))
                    .find(|agent| agent.id == id)?;
                (archived, true)
            }
        };
        (found.0.system.is_none()).then_some(found)
    }

    /// What the agent menu reads of agent `id`; `None` for one the app
    /// does not know.
    pub(in crate::app) fn agent_facts(&self, id: &str) -> Option<AgentFacts> {
        let (agent, archived) = self.menu_agent(id)?;
        let on_screen = id == self.active_agent_id;
        let turn = on_screen && matches!(self.state(), AppState::Processing);
        let busy = turn || agent.running || agent.starting || agent.waiting || agent.reconnecting;
        let cloud = (self.placement_of(id) == PlacementView::Cloud).then(|| CloudFacts {
            own: self.cloud_owner(id).is_some_and(|owner| owner.is_none()),
            asleep: self
                .placement_state_of(id)
                .is_some_and(|state| state.asleep),
        });
        Some(AgentFacts {
            archived,
            busy,
            held: agent.held,
            coordinator: self.channels().iter().any(|c| c.coordinator_id == id),
            on_screen,
            host_tab_here: !self.channel_app(),
            cloud,
        })
    }

    /// The menu of agent `id`: what it was opened on and its items;
    /// `None` for an agent the app does not know.
    pub(in crate::app) fn agent_menu(&self, id: &str) -> Option<RowMenu> {
        let items = agent_actions(&self.agent_facts(id)?)
            .into_iter()
            .map(MenuItem::AgentAction)
            .collect();
        Some((MenuTarget::AgentActions(id.to_string()), items))
    }

    /// Open the menu of agent `agent_id` at a screen cell, for a front
    /// end that found the agent under a right click itself (a code or an
    /// avatar in the chat it draws). Returns whether a menu opened.
    pub fn open_agent_menu(&mut self, agent_id: &str, column: u16, row: u16) -> bool {
        let Some((target, items)) = self.agent_menu(agent_id) else {
            return false;
        };
        self.open_menu_at(target, items, column, row)
    }

    /// Open the menu of `target` with `items` at a screen cell, unless it
    /// has none. Returns whether it opened.
    pub(in crate::app) fn open_menu_at(
        &mut self,
        target: MenuTarget,
        items: Vec<MenuItem>,
        column: u16,
        row: u16,
    ) -> bool {
        if items.is_empty() {
            return false;
        }
        let at = ratatui::layout::Position::new(column, row);
        self.context_menu = Some(super::ContextMenu::new(target, items, at));
        self.ticks.redraw = true;
        true
    }
}
