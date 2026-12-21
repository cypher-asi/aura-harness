//! How far an agent got with each plan it wrote, read back from its
//! record: the todo list it last left while working on each plan.
//!
//! A cloud agent's plan files stay as `create_plan` wrote them: nothing
//! on its machine mirrors its todo list into them, as a local turn does
//! (`sync_todo_list`). Its record, which the hub copies here, holds every
//! `create_plan` and `todo_write` call, so each plan's progress can be
//! rebuilt from it, for plans written long ago as for the one under way.
//!
//! The record is replayed oldest first. A successful `create_plan` makes
//! its plan the one the agent works on; writes, assignments and reports
//! change the list as on the node, and
//! the list it leaves is that plan's, as long as it shares a todo with the
//! plan (a list left over from earlier work is not). Only the newest
//! [`PLAN_SCAN_LIMIT`] entries are read: plans written before them are
//! left as their files have them.

use super::*;
use aura_exec_tools::todo::{apply_reports, TodoItem};

/// Entries at the end of a record read for its plans' progress.
pub const PLAN_SCAN_LIMIT: usize = 4_000;

/// The plans an agent's record tells of.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecordedPlans {
    /// The todo list the agent last left on each plan, by its
    /// workspace-relative path
    pub lists: HashMap<String, Vec<TodoItem>>,
    /// The plan it last wrote or worked on ([`latest_plan_path_in`])
    pub latest: Option<String>,
}

/// The plans of `agent_id`'s record ([`recorded_plan_lists`]), from its
/// newest [`PLAN_SCAN_LIMIT`] entries; empty when it can't be read.
#[must_use]
pub fn recorded_plans_of(store: &dyn ReadStore, agent_id: AgentId) -> RecordedPlans {
    let entries = match scan_tail(store, agent_id, PLAN_SCAN_LIMIT) {
        Ok(entries) => entries,
        Err(e) => {
            warn!(%agent_id, error = %e, "Failed to scan record for plan progress");
            return RecordedPlans::default();
        }
    };
    RecordedPlans {
        lists: recorded_plan_lists(&entries),
        latest: latest_plan_path_in(&entries),
    }
}

/// The plan a successful `create_plan` call wrote: its path, and its
/// todos' ids and contents as the call gave them.
struct Written {
    path: String,
    todos: Vec<(String, String)>,
}

impl Written {
    /// Replacing the list does not reset omitted plan steps. Keep the
    /// last explicit state for each plan id, not a prefix of closed steps.
    fn follow(&self, steps: &mut Vec<TodoItem>, list: &[TodoItem]) {
        if self.todos.is_empty() {
            *steps = list.to_vec();
            return;
        }
        for (id, content) in &self.todos {
            let Some(item) = list
                .iter()
                .find(|t| t.id == *id)
                .or_else(|| list.iter().find(|t| t.content.trim() == content.trim()))
            else {
                continue;
            };
            let mut step = item.clone();
            step.id.clone_from(id);
            if let Some(old) = steps.iter_mut().find(|t| t.id == *id) {
                *old = step;
            } else {
                steps.push(step);
            }
        }
    }

    /// Whether `list` works on this plan: it holds one of its todos, by id
    /// or by content. A plan whose todos the call didn't give takes any.
    fn shares_a_todo(&self, list: &[TodoItem]) -> bool {
        self.todos.is_empty()
            || list.iter().any(|item| {
                self.todos
                    .iter()
                    .any(|(id, content)| item.id == *id || item.content.trim() == content.trim())
            })
    }
}

/// The plan `execution` wrote, if it is a successful `create_plan`.
fn written(execution: &ToolExecution) -> Option<Written> {
    if execution.tool != CREATE_PLAN_TOOL_NAME {
        return None;
    }
    let path = plan_path_from_output(execution.result.as_deref()?)?.to_string();
    let todos = execution
        .args
        .get("todos")
        .and_then(Value::as_array)
        .map(|todos| {
            todos
                .iter()
                .filter_map(|todo| {
                    let id = todo.get("id")?.as_str()?.to_string();
                    let content = todo.get("content")?.as_str()?.to_string();
                    Some((id, content))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Written { path, todos })
}

/// The todo list each plan of `entries` (oldest first) was last left
/// with, by plan path; see the module docs.
#[must_use]
pub fn recorded_plan_lists(entries: &[RecordEntry]) -> HashMap<String, Vec<TodoItem>> {
    let mut lists = HashMap::new();
    let mut list: Vec<TodoItem> = Vec::new();
    let mut plan: Option<Written> = None;
    for entry in entries {
        let next = match entry.tx.tx_type {
            TransactionType::UserPrompt => apply_reports(&list, &format::prompt_text(&entry.tx)),
            TransactionType::ToolExecution => {
                let Some(call) =
                    tool_execution(entry).filter(|c| c.decision == ToolGateVerdict::Approved)
                else {
                    continue;
                };
                if !call.is_error {
                    if let Some(wrote) = written(&call) {
                        plan = Some(wrote);
                        continue;
                    }
                }
                crate::event_loop::agents::replay_todo_call(
                    &list,
                    &call.tool,
                    &call.args,
                    call.result.as_deref().unwrap_or_default(),
                    call.is_error,
                )
            }
            _ => None,
        };
        let Some(next) = next else { continue };
        list = next;
        if let Some(plan) = plan.as_ref().filter(|plan| plan.shares_a_todo(&list)) {
            let steps = lists
                .entry(plan.path.clone())
                .or_insert_with(Vec::<TodoItem>::new);
            plan.follow(steps, &list);
        }
    }
    lists
}
