//! Who a to-do was given to: its assignee, a code or a role or a name,
//! resolved to one agent.
//!
//! In a channel the open channel's members, archived ones included, are
//! searched first, so a finished item still names the member that did it.
//! Only when no member answers to the assignee at all are the other
//! agents searched: a role two members share names neither of them, and
//! not some third agent elsewhere either.

use super::TodoAgent;
use crate::app::App;
use crate::events::{AgentSummary, TodoView};
use std::time::Duration;

/// How an assignee matched a list of agents.
enum Found<'a> {
    /// Exactly one agent answers to it
    One(&'a AgentSummary),
    /// Some answer to it, but no single one
    Several,
    /// None does
    None,
}

impl App {
    /// The agent `todo`, of the list on screen, was given to, if any.
    #[must_use]
    pub(crate) fn todo_agent(&self, todo: &TodoView) -> Option<TodoAgent> {
        let assignee = todo.assignee.as_deref().map(str::trim)?;
        if assignee.is_empty() {
            return None;
        }
        let agent = self.find_assignee(assignee);
        // Held for a front end's tests, the timer stands still as the
        // loading waits do ([`Self::hold_loading_waits`]); else it runs on
        // the frame clock, which a test holds to see no time pass.
        let held = self.switching.waits_held;
        let now = self.frame_now();
        let running_for = self
            .todo_drawer
            .started
            .get(&(self.active_agent_id().to_string(), todo.content.clone()))
            .map(|&at| {
                if held {
                    Duration::ZERO
                } else {
                    now.saturating_duration_since(at)
                }
            });
        Some(TodoAgent {
            label: agent
                .and_then(|agent| agent.code.clone())
                .unwrap_or_else(|| assignee.to_string()),
            working: agent.map(|agent| agent.running),
            running_for,
        })
    }

    /// The agent `assignee` names, as `(id, name)`: among the open
    /// channel's members, archived or not, first, then every agent
    /// listed.
    pub(in crate::app) fn assignee_agent(&self, assignee: &str) -> Option<(String, String)> {
        self.find_assignee(assignee)
            .map(|agent| (agent.id.clone(), agent.name.clone()))
    }

    /// The one agent `assignee` names; see the module's doc.
    fn find_assignee(&self, assignee: &str) -> Option<&AgentSummary> {
        let assignee = assignee.trim();
        if assignee.is_empty() {
            return None;
        }
        let members = self
            .open_channel()
            .into_iter()
            .flat_map(|channel| channel.members.iter().chain(&channel.archived_members));
        match find_among(members, assignee) {
            Found::One(agent) => Some(agent),
            Found::Several => None,
            Found::None => match find_among(self.agents.iter(), assignee) {
                Found::One(agent) => Some(agent),
                Found::Several | Found::None => None,
            },
        }
    }
}

/// The agent `assignee` names among `agents`: the one with that code, else
/// the only instance of that permanent agent or the only one by that name.
fn find_among<'a>(
    agents: impl Iterator<Item = &'a AgentSummary> + Clone,
    assignee: &str,
) -> Found<'a> {
    let by_code = agents.clone().find(|agent| {
        agent
            .code
            .as_deref()
            .is_some_and(|code| code.eq_ignore_ascii_case(assignee))
    });
    if let Some(agent) = by_code {
        return Found::One(agent);
    }
    let mut named = agents
        .filter(|agent| agent.definition.as_deref() == Some(assignee) || agent.name == assignee);
    match (named.next(), named.next()) {
        (Some(only), None) => Found::One(only),
        (Some(_), Some(_)) => Found::Several,
        (None, _) => Found::None,
    }
}
