//! The board's state: each agent's current task and workspace.

use super::*;

/// An agent's task while it works on it.
pub(super) struct Current {
    /// Where the task is kept
    pub(super) workspace: PathBuf,
    pub(super) record: TaskRecord,
    /// Whether it is on disk and shown yet: a request is not until its
    /// turn does something
    pub(super) saved: bool,
    /// Whether the end of the agent's turn settles it
    /// ([`TaskBoard::end_request`]): a request, or a task a harness notice
    /// reopened. A task handed over by a `task` call waits for that call
    /// to report instead ([`TaskBoard::finish_spawn`]).
    pub(super) settles_with_turn: bool,
    /// The todo id of each of `record.view.items`, in order. The views
    /// carry no ids, and a spawn names its todo by id.
    pub(super) item_ids: Vec<String>,
    /// For each todo id, the newest task spawned to do it. Kept apart
    /// from the items because every todo update replaces them whole and
    /// the link has to outlive that.
    pub(super) todo_tasks: HashMap<String, String>,
}

impl Current {
    pub(super) fn new(
        workspace: PathBuf,
        record: TaskRecord,
        saved: bool,
        settles_with_turn: bool,
    ) -> Self {
        Self {
            workspace,
            record,
            saved,
            settles_with_turn,
            item_ids: Vec::new(),
            todo_tasks: HashMap::new(),
        }
    }

    /// The task `task` does the todo `todo` now, in place of any earlier
    /// one. Returns whether an item already on the list changed.
    fn link_todo(&mut self, todo: &str, task: &str) -> bool {
        self.todo_tasks.insert(todo.to_string(), task.to_string());
        let mut changed = false;
        for (id, item) in self.item_ids.iter().zip(&mut self.record.view.items) {
            if id == todo && item.task.as_deref() != Some(task) {
                item.task = Some(task.to_string());
                changed = true;
            }
        }
        changed
    }

    /// The todo list is now `items`, each with its todo id; an item a
    /// spawned task is doing names it.
    pub(super) fn set_items(&mut self, items: Vec<(String, TodoView)>) {
        let (ids, mut views): (Vec<String>, Vec<TodoView>) = items.into_iter().unzip();
        for (id, view) in ids.iter().zip(&mut views) {
            if let Some(task) = self.todo_tasks.get(id) {
                view.task = Some(task.clone());
            }
        }
        self.item_ids = ids;
        self.record.view.items = views;
    }
}

/// Link the todo `todo` of `parent`'s current task to the spawned task
/// `task`, saving the parent when an item it shows changed. Returns what
/// to show then.
pub(super) fn link_parent(
    board: &mut Board,
    parent: AgentId,
    todo: &str,
    task: &str,
    now: u64,
) -> Option<(PathBuf, TaskView)> {
    let current = board.current.get_mut(&parent)?;
    if !current.link_todo(todo, task) {
        return None;
    }
    current.record.view.updated_ms = now;
    current.saved = true;
    keep(&current.workspace, &current.record);
    Some((current.workspace.clone(), current.record.view.clone()))
}

#[derive(Default)]
pub(super) struct Board {
    pub(super) current: HashMap<AgentId, Current>,
    /// Each agent's workspace, as last shown
    pub(super) workspaces: HashMap<AgentId, PathBuf>,
    /// Workspaces whose tasks left running by an earlier run were marked
    /// open
    pub(super) recovered: HashSet<PathBuf>,
}

/// Every task kept in the folders `dirs` by the agents with the hex ids
/// `agents`, newest first; tasks of other agents are left out.
fn channel_tasks(dirs: &HashSet<PathBuf>, agents: &HashSet<String>) -> Vec<TaskView> {
    let mut records: Vec<TaskRecord> = Vec::new();
    for dir in dirs {
        for record in load_all(dir) {
            if agents.contains(&record.view.agent_id) {
                records.push(record);
            }
        }
    }
    records.sort_by(|a, b| (b.created_ms, &b.view.id).cmp(&(a.created_ms, &a.view.id)));
    records.into_iter().map(|record| record.view).collect()
}

/// Every task of channel `channel_id`'s members, newest first. A member
/// works in its own folder, else the one of the agents that spawned it
/// or its project's, else the workspace of its running kernel; a member
/// with none has no tasks. A workspace several members share is read
/// once, on a blocking thread, with the board unlocked: a channel's
/// tasks can be many files.
///
/// # Errors
/// Returns an error if the channel's members cannot be read.
pub(crate) async fn channel_task_views(
    hub: &AgentHub,
    channel_id: &str,
) -> anyhow::Result<Vec<TaskView>> {
    let workspaces = member_workspaces(hub, channel_id).await?;
    let agents: HashSet<String> = workspaces.keys().map(AgentId::to_hex).collect();
    let distinct: HashSet<PathBuf> = workspaces.into_values().collect();
    Ok(tokio::task::spawn_blocking(move || channel_tasks(&distinct, &agents)).await?)
}

/// Where each member of channel `channel_id` works ([`channel_task_views`]).
async fn member_workspaces(
    hub: &AgentHub,
    channel_id: &str,
) -> anyhow::Result<HashMap<AgentId, PathBuf>> {
    let members = super::super::channels::member_ids(hub, channel_id).await?;
    let (mut workspaces, missing): (HashMap<AgentId, PathBuf>, Vec<AgentId>) = {
        let registry = lock(&hub.registry);
        let mut found = HashMap::new();
        let mut missing = Vec::new();
        for agent in members {
            match registry.project_folder(agent) {
                Some(folder) => {
                    found.insert(agent, folder);
                }
                None => missing.push(agent),
            }
        }
        (found, missing)
    };
    for agent in missing {
        if let Some(kernel) = hub.running_kernel(agent) {
            workspaces.insert(agent, kernel.agent_workspace());
        }
    }
    Ok(workspaces)
}
