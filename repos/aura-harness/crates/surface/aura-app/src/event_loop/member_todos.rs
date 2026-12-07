//! Each channel member's todo list and usage, sent to the UI at startup
//! so its card in MEMBERS shows them straight after a restart, before its
//! list changes, its next turn ends or its chat is opened
//! ([`super::startup`]).
//!
//! The UI keeps each agent's todos and session totals with its chat,
//! filled by [`UiCommand::SetTodos`] and [`UiCommand::SetSessionTotals`]
//! addressed to it; at startup only the agent on screen gets its session
//! sent. This sends every other listed member its own: its session's
//! when the session is open here, else what its current checkpoint keeps
//! ([`Checkpoints::load_current_at_rest`]), which for a cloud member is
//! the copy of its machine's session. A member whose work runs is left
//! out: its turn sends newer ones as it goes. Checkpoints are read off the
//! async threads, the conversation in them skipped.
//!
//! [`Checkpoints::load_current_at_rest`]: crate::session_checkpoint::Checkpoints::load_current_at_rest

use super::agent_events::AgentUi;
use super::hud::{session_totals, todo_views};
use super::LoopState;
use aura_agent::checkpoint::SessionAtRest;
use aura_core_types::AgentId;
use aura_ui::UiCommand;
use std::collections::HashSet;
use tracing::warn;

/// Send each listed channel member but the agent on screen its todo
/// list, when it has one, and its usage.
pub(super) async fn send_member_todos(state: &LoopState<'_>) {
    let mut sessions = Vec::new();
    let mut unopened = Vec::new();
    for agent in members_at_rest(state).await {
        match state.idle.get(&agent) {
            Some(session) => sessions.push((
                agent,
                SessionAtRest {
                    started_ms: session.started_ms,
                    todos: session.todos.clone(),
                    usage: session.usage.clone(),
                },
            )),
            None => unopened.push(agent),
        }
    }
    sessions.extend(saved_sessions(state, unopened).await);
    for (agent, session) in sessions {
        let ui = AgentUi::new(state.commands.clone(), agent);
        let copied = !state.idle.contains_key(&agent) && state.cloud.is_cloud(agent);
        for command in commands_for(&session, copied) {
            ui.send(command).await;
        }
    }
}

/// What a member's card is sent of `session`: its todo list, when it has
/// one, then its totals.
fn commands_for(session: &SessionAtRest, copied: bool) -> Vec<UiCommand> {
    let todos =
        (!session.todos.is_empty()).then(|| UiCommand::SetTodos(todo_views(&session.todos)));
    let totals = UiCommand::SetSessionTotals(if copied {
        super::hud::copied_session_totals(&session.usage, session.started_ms)
    } else {
        session_totals(&session.usage, session.started_ms)
    });
    todos.into_iter().chain([totals]).collect()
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

/// What the current checkpoints of `agents` keep of their sessions, for
/// those that have one.
async fn saved_sessions(
    state: &LoopState<'_>,
    agents: Vec<AgentId>,
) -> Vec<(AgentId, SessionAtRest)> {
    let Some(checkpoints) = state.hub.factory.checkpoints.clone() else {
        return Vec::new();
    };
    if agents.is_empty() {
        return Vec::new();
    }
    let read = tokio::task::spawn_blocking(move || {
        agents
            .into_iter()
            .filter_map(|agent| Some((agent, checkpoints.load_current_at_rest(agent)?)))
            .collect()
    });
    read.await.unwrap_or_else(|error| {
        warn!(%error, "Reading the members' saved sessions failed");
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_checkpoint::SessionUsage;
    use aura_exec_tools::todo::{TodoItem, TodoStatus};

    fn at_rest(todos: Vec<TodoItem>) -> SessionAtRest {
        SessionAtRest {
            started_ms: 1_000,
            todos,
            usage: SessionUsage {
                calls: 2,
                output_tokens: 40,
                ..SessionUsage::default()
            },
        }
    }

    #[test]
    fn a_member_at_rest_gets_its_todos_and_totals_with_its_start() {
        let todo = TodoItem {
            id: "1".to_string(),
            content: "ship it".to_string(),
            status: TodoStatus::Pending,
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        };
        let commands = commands_for(&at_rest(vec![todo]), false);
        assert!(matches!(&commands[0], UiCommand::SetTodos(todos) if todos.len() == 1));
        let UiCommand::SetSessionTotals(totals) = &commands[1] else {
            panic!("no totals: {commands:?}");
        };
        assert_eq!(
            (totals.calls, totals.output_tokens, totals.started_ms),
            (2, 40, Some(1_000))
        );

        let commands = commands_for(&at_rest(Vec::new()), true);
        assert_eq!(commands.len(), 1, "no empty todo list");
        assert!(matches!(commands[0], UiCommand::SetSessionTotals(_)));
    }
}
