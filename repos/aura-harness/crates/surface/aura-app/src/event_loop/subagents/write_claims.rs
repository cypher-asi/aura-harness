//! Which write subtasks hold which part of each workspace.
//!
//! A write subtask claims its workspace whole, or only the paths its
//! `task` call names, or else the paths of the todo it does ([`Scope`]).
//! Claims that share no path are held side by side; a whole claim shares
//! every path. A claim waits while one held there, or one queued there
//! before it, shares a path with it, so a whole claim is not starved by
//! a stream of narrow ones. Every release wakes the claims waiting in
//! that workspace to look again.
//!
//! The claims also keep the paths of each agent's todos, as its turns
//! report them, so a `task` call naming a todo claims that todo's paths.

use super::*;
use aura_exec_tools::todo::{paths_overlap, TodoItem};
use tokio::sync::watch;

/// What part of its workspace a write subtask claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Scope {
    /// All of it
    Whole,
    /// These files or folders, relative to the workspace; a glob stands
    /// for the folder before its first wildcard
    Paths(Vec<String>),
}

impl Scope {
    /// The paths `paths` lists, or the whole workspace when it lists none.
    pub(super) fn of(paths: &[String]) -> Self {
        let listed: Vec<String> = paths
            .iter()
            .map(|path| path.trim())
            .filter(|path| !path.is_empty())
            .map(str::to_string)
            .collect();
        if listed.is_empty() {
            Self::Whole
        } else {
            Self::Paths(listed)
        }
    }

    /// Whether `self` and `other` name some of the same files.
    fn shares(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Paths(ours), Self::Paths(theirs)) => ours
                .iter()
                .any(|a| theirs.iter().any(|b| paths_overlap(a, b))),
            _ => true,
        }
    }

    /// The files of `files` (absolute, or relative to `workspace`) it
    /// doesn't name, relative to `workspace`; none for a whole claim.
    pub(super) fn outside(&self, files: &[String], workspace: &Path) -> Vec<String> {
        let Self::Paths(paths) = self else {
            return Vec::new();
        };
        files
            .iter()
            .map(|file| relative(file, workspace))
            .filter(|file| !paths.iter().any(|path| paths_overlap(path, file)))
            .collect()
    }
}

/// `file` relative to `workspace` when it lies inside it.
fn relative(file: &str, workspace: &Path) -> String {
    Path::new(file)
        .strip_prefix(workspace)
        .map_or_else(|_| file.to_string(), |rest| rest.display().to_string())
}

/// One claim, held or waiting.
struct Entry {
    id: u64,
    /// Who claims it, for the claims that wait on it
    holder: String,
    scope: Scope,
    held: bool,
}

/// The claims on one workspace, oldest first, and what tells its waiting
/// claims to look again.
struct Workspace {
    entries: Vec<Entry>,
    released: watch::Sender<u64>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            released: watch::channel(0).0,
        }
    }
}

#[derive(Default)]
struct Claims {
    workspaces: HashMap<PathBuf, Workspace>,
    last_id: u64,
    /// Per agent, the paths of each of its todos that lists some
    todo_paths: HashMap<AgentId, HashMap<String, Vec<String>>>,
}

/// The write claims on every workspace, and the paths of the agents'
/// todos they are taken from.
#[derive(Default)]
pub(crate) struct WriteClaims {
    claims: Mutex<Claims>,
}

impl WriteClaims {
    /// Queue a claim by `holder` on `scope` of `workspace`; it holds
    /// nothing until [`Claim::take`] succeeds.
    pub(super) fn queue(&self, workspace: PathBuf, holder: &str, scope: Scope) -> Claim<'_> {
        let mut claims = lock(&self.claims);
        claims.last_id += 1;
        let id = claims.last_id;
        claims
            .workspaces
            .entry(workspace.clone())
            .or_default()
            .entries
            .push(Entry {
                id,
                holder: holder.to_string(),
                scope: scope.clone(),
                held: false,
            });
        Claim {
            claims: self,
            workspace,
            id,
            scope,
        }
    }

    /// Keep the paths of `agent`'s `todos`, its latest list.
    pub(super) fn set_todos(&self, agent: AgentId, todos: &[TodoItem]) {
        let paths: HashMap<String, Vec<String>> = todos
            .iter()
            .filter(|todo| !todo.paths.is_empty())
            .map(|todo| (todo.id.clone(), todo.paths.clone()))
            .collect();
        let mut claims = lock(&self.claims);
        if paths.is_empty() {
            claims.todo_paths.remove(&agent);
        } else {
            claims.todo_paths.insert(agent, paths);
        }
    }

    /// The paths `agent`'s todo `todo` lists; none when it lists none or
    /// isn't known.
    pub(super) fn todo_paths(&self, agent: AgentId, todo: &str) -> Vec<String> {
        lock(&self.claims)
            .todo_paths
            .get(&agent)
            .and_then(|todos| todos.get(todo))
            .cloned()
            .unwrap_or_default()
    }
}

/// Why a claim can't be held yet.
pub(super) struct Busy {
    /// Who holds, or waits ahead with, a claim sharing its paths
    pub(super) holder: String,
    /// Whether either claim is on the whole workspace
    pub(super) whole: bool,
    /// Changes when a claim in the workspace is released
    pub(super) released: watch::Receiver<u64>,
}

/// A claim on part of a workspace, queued by [`WriteClaims::queue`] and
/// held once [`Self::take`] succeeds. Dropping it releases it.
pub(super) struct Claim<'a> {
    claims: &'a WriteClaims,
    workspace: PathBuf,
    id: u64,
    scope: Scope,
}

impl Claim<'_> {
    pub(super) fn scope(&self) -> &Scope {
        &self.scope
    }

    /// Hold the claim, unless a claim held in its workspace, or queued
    /// there before it, shares a path with it.
    pub(super) fn take(&self) -> Result<(), Busy> {
        let mut claims = lock(&self.claims.claims);
        let Some(workspace) = claims.workspaces.get_mut(&self.workspace) else {
            return Ok(());
        };
        let blocker = workspace.entries.iter().find(|entry| {
            entry.id != self.id
                && (entry.held || entry.id < self.id)
                && entry.scope.shares(&self.scope)
        });
        if let Some(blocker) = blocker {
            return Err(Busy {
                holder: blocker.holder.clone(),
                whole: blocker.scope == Scope::Whole || self.scope == Scope::Whole,
                released: workspace.released.subscribe(),
            });
        }
        if let Some(entry) = workspace.entries.iter_mut().find(|e| e.id == self.id) {
            entry.held = true;
        }
        Ok(())
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut claims = lock(&self.claims.claims);
        if let Some(workspace) = claims.workspaces.get_mut(&self.workspace) {
            workspace.entries.retain(|entry| entry.id != self.id);
            workspace.released.send_modify(|n| *n = n.wrapping_add(1));
        }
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
