//! Each channel member's todo list, sent to the UI at startup so its card
//! in MEMBERS shows it straight after a restart, before its list changes
//! or its chat is opened ([`super::startup`]).
//!
//! The UI keeps each agent's todos with its chat, filled by
//! [`UiCommand::SetTodos`] addressed to it; at startup only the agent on
//! screen gets its session sent. This sends every other listed member
//! its list: its session's when the session is open here, else the one
//! its current checkpoint keeps, which for a cloud member is the copy of
//! its machine's session. A member whose work runs is left out: its turn
//! sends a newer list as it goes. Checkpoints are read off the async
//! threads, the conversation in them skipped.

use super::agent_events::AgentUi;
use super::hud::todo_views;
use super::LoopState;
use aura_core_types::AgentId;
use aura_exec_tools::todo::TodoItem;
use aura_ui::UiCommand;
use std::collections::HashSet;
use tracing::warn;

/// Send each listed channel member but the agent on screen its todo
/// list, when it has one.
pub(super) async fn send_member_todos(state: &LoopState<'_>) {
    let mut lists = Vec::new();
    let mut unopened = Vec::new();
    for agent in members_at_rest(state).await {
        match state.idle.get(&agent) {
            Some(session) => lists.push((agent, session.todos.clone())),
            None => unopened.push(agent),
        }
    }
    lists.extend(saved_todos(state, unopened).await);
    for (agent, todos) in lists.into_iter().filter(|(_, todos)| !todos.is_empty()) {
        AgentUi::new(state.commands.clone(), agent)
            .send(UiCommand::SetTodos(todo_views(&todos)))
            .await;
    }
}

/// The agents listed in the channels' MEMBERS, each once, but the agent
/// on screen and those whose work runs. Programmed rows have no agent id
/// and are left out.
async fn members_at_rest(state: &LoopState<'_>) -> Vec<AgentId> {
    let channels = match super::channels::channel_summaries(&state.hub).await {
        Ok(channels) => channels,
        Err(error) => {
            warn!(error = %format!("{error:#}"), "Could not list the channels' members for their todos");
            return Vec::new();
        }
    };
    let mut seen = HashSet::new();
    channels
        .iter()
        .flat_map(|channel| &channel.members)
        .filter_map(|member| AgentId::from_hex(&member.id).ok())
        .filter(|agent| *agent != state.active && seen.insert(*agent))
        .filter(|agent| !state.hub.is_running(*agent) && !state.cloud.is_running(*agent))
        .collect()
}

/// The todo lists the current checkpoints of `agents` keep, for those
/// that have one.
async fn saved_todos(state: &LoopState<'_>, agents: Vec<AgentId>) -> Vec<(AgentId, Vec<TodoItem>)> {
    let Some(checkpoints) = state.hub.factory.checkpoints.clone() else {
        return Vec::new();
    };
    if agents.is_empty() {
        return Vec::new();
    }
    let read = tokio::task::spawn_blocking(move || {
        agents
            .into_iter()
            .filter_map(|agent| Some((agent, checkpoints.load_current_todos(agent)?)))
            .collect()
    });
    read.await.unwrap_or_else(|error| {
        warn!(%error, "Reading the members' saved todo lists failed");
        Vec::new()
    })
}
