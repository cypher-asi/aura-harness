//! Which write subtasks hold which part of each workspace.
//!
//! A write subtask claims its workspace whole, or only the paths its
//! `task` call names, or else the paths of the todo it does ([`Scope`]).
//! The claims themselves are the engine's
//! ([`aura_engine::agents::write_claims`]): claims that share no path are
//! held side by side, and a claim waits while one held there, or queued
//! there before it, shares a path with it.
//!
//! Here the claims also keep the paths of each agent's todos, as its
//! turns report them, so a `task` call naming a todo claims that todo's
//! paths.

use super::*;
pub(super) use aura_engine::agents::write_claims::{Busy, Claim, Scope};
use aura_exec_tools::todo::TodoItem;

/// The write claims on every workspace, and the paths of the agents'
/// todos they are taken from.
#[derive(Default)]
pub(crate) struct WriteClaims {
    claims: aura_engine::agents::write_claims::WriteClaims,
    /// Per agent, the paths of each of its todos that lists some
    todo_paths: Mutex<HashMap<AgentId, HashMap<String, Vec<String>>>>,
}

impl WriteClaims {
    /// Queue a claim by `agent`, named `holder`, on `scope` of
    /// `workspace`; it holds nothing until [`Claim::take`] succeeds.
    pub(super) fn queue(
        &self,
        workspace: PathBuf,
        (agent, holder): (AgentId, &str),
        scope: Scope,
    ) -> Claim {
        self.claims.queue(workspace, agent, holder, scope)
    }

    /// Keep the paths of `agent`'s `todos`, its latest list.
    pub(super) fn set_todos(&self, agent: AgentId, todos: &[TodoItem]) {
        let paths: HashMap<String, Vec<String>> = todos
            .iter()
            .filter(|todo| !todo.paths.is_empty())
            .map(|todo| (todo.id.clone(), todo.paths.clone()))
            .collect();
        let mut todo_paths = lock(&self.todo_paths);
        if paths.is_empty() {
            todo_paths.remove(&agent);
        } else {
            todo_paths.insert(agent, paths);
        }
    }

    /// The paths `agent`'s todo `todo` lists; none when it lists none or
    /// isn't known.
    pub(super) fn todo_paths(&self, agent: AgentId, todo: &str) -> Vec<String> {
        lock(&self.todo_paths)
            .get(&agent)
            .and_then(|todos| todos.get(todo))
            .cloned()
            .unwrap_or_default()
    }
}

impl AgentHub {
    /// Keep the paths of `agent`'s `todos`, so a `task` call naming one
    /// of them claims its paths.
    pub(crate) fn note_todos(&self, agent: AgentId, todos: &[TodoItem]) {
        self.write_claims.set_todos(agent, todos);
    }

    /// What a write subtask for `request` claims: the paths the call
    /// names, else those of the todo it does, else the whole workspace.
    pub(super) fn write_scope(&self, request: &SubagentDispatchRequest) -> Scope {
        if !request.paths.is_empty() {
            return Scope::of(&request.paths);
        }
        let todo = request
            .todo_id
            .as_deref()
            .map(|todo| self.write_claims.todo_paths(request.parent_agent_id, todo))
            .unwrap_or_default();
        Scope::of(&todo)
    }
}

/// What a write subtask waiting on `busy`, claiming `scope`, shows.
pub(super) fn queued_note(busy: &Busy, scope: &Scope) -> String {
    match scope {
        Scope::Paths(paths) if !busy.whole => format!(
            "Queued: {} is editing some of the same files ({}). This agent starts when it \
             finishes.",
            busy.holder,
            paths.join(", ")
        ),
        _ => format!(
            "Queued: {} is editing this workspace. This agent starts when it finishes.",
            busy.holder
        ),
    }
}
