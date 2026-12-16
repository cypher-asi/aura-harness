//! How far the step under way of the plan a member builds is, from the
//! sub-work of it that finished ([`StepShare`]), so its plan row moves
//! while one long step runs instead of only as each step closes.
//!
//! Nothing new is sent for it: the hub reads two signals it already
//! gets live, for a local member from its turn's events and for a cloud
//! member from its machine's stream.
//!
//! - **Extra todo items** ([`StepWork::note_todos`]): items on the
//!   member's list that are none of the plan's steps, by id or content.
//!   Each belongs to the step under way when it first appeared, is done
//!   once completed and does not count once cancelled. A list none of
//!   whose items is a step (one with ids of its own, which the plan
//!   follows by position) has no extras. A local member's plan takes
//!   its extra items in as steps, so its row finds none.
//! - **Helper calls** ([`StepWork::call_started`], [`StepWork::call_input`],
//!   [`StepWork::call_ended`]): `task` calls only. As a call ends its
//!   latest input is read: one naming a `todo_id` moves that todo
//!   already, a detached one ends before its work does, and a failed one
//!   finished nothing, so none of them counts. Any other is done, for
//!   the step under way as it ends. A call still open counts, not done,
//!   toward the step under way now.
//!
//! # Invariants
//!
//! - The step under way is the first step in progress, else the first
//!   one still open ([`step_under_way`]); a plan with every step closed
//!   has none, and no share.
//! - The share is done units over all units plus one, in whole percent:
//!   the one is the step's own wrap-up, so it never reaches 100 and only
//!   the step closing moves the count on.
//! - It never goes back: the highest percent shown for a step is kept,
//!   and a share below it reads as it. No finished sub-work is no share.
//! - A new plan path starts the member's work over.

use aura_core_types::AgentId;
use aura_exec_tools::agents::task::TASK_TOOL_NAME;
use aura_exec_tools::todo::{TodoItem, TodoStatus};
use aura_ui::events::{StepShare, TodoState, TodoView};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The sub-work of the plan each member builds.
#[derive(Debug, Default)]
pub(crate) struct StepWork {
    members: Mutex<HashMap<AgentId, MemberWork>>,
}

/// One member's sub-work.
#[derive(Debug, Default)]
struct MemberWork {
    /// The plan it is of, once a share was asked for
    path: Option<String>,
    /// The id of the step under way when the plan was last looked at
    current: Option<String>,
    /// Extra todo items, by item id
    extras: HashMap<String, Extra>,
    /// `task` calls still open, by call id, with their latest input
    open: HashMap<String, String>,
    /// Helper calls that finished, each with its step's id; `None` for
    /// one that ended before the plan was looked at, which goes to the
    /// step under way at the next look
    finished: Vec<Option<String>>,
    /// The highest percent shown for each step, by step id
    shown: HashMap<String, u8>,
    /// What the last look found
    last: Option<StepShare>,
}

/// An extra todo item: the step it is part of, and how it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Extra {
    step: String,
    status: TodoStatus,
}

impl StepWork {
    fn members(&self) -> MutexGuard<'_, HashMap<AgentId, MemberWork>> {
        self.members.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `agent`'s todo list is `items` now, building the plan whose steps
    /// are `steps`: note the items that are none of them.
    pub(crate) fn note_todos(&self, agent: AgentId, steps: &[TodoView], items: &[TodoItem]) {
        let mut members = self.members();
        let work = members.entry(agent).or_default();
        work.current = step_under_way(steps).map(|(_, id)| id);
        let Some(current) = work.current.clone() else {
            return;
        };
        let listed = items.iter().filter(|item| is_step(steps, item)).count();
        if listed == 0 {
            work.extras.clear();
            return;
        }
        let mut extras = HashMap::new();
        for item in items.iter().filter(|item| !is_step(steps, item)) {
            let step = work
                .extras
                .get(&item.id)
                .map_or_else(|| current.clone(), |extra| extra.step.clone());
            let status = item.status;
            extras.insert(item.id.clone(), Extra { step, status });
        }
        work.extras = extras;
    }

    /// `agent` started tool call `id` of tool `name`.
    pub(crate) fn call_started(&self, agent: AgentId, id: &str, name: &str) {
        if name == TASK_TOOL_NAME {
            let mut members = self.members();
            let work = members.entry(agent).or_default();
            work.open.insert(id.to_string(), String::new());
        }
    }

    /// `agent`'s tool call `id` has `input` so far.
    pub(crate) fn call_input(&self, agent: AgentId, id: &str, input: &str) {
        let mut members = self.members();
        let open = members
            .get_mut(&agent)
            .and_then(|work| work.open.get_mut(id));
        if let Some(latest) = open {
            input.clone_into(latest);
        }
    }

    /// `agent`'s tool call `id` ended, `ok` or failed. Returns whether it
    /// was a helper call that counts as finished sub-work.
    pub(crate) fn call_ended(&self, agent: AgentId, id: &str, ok: bool) -> bool {
        let mut members = self.members();
        let Some(work) = members.get_mut(&agent) else {
            return false;
        };
        let Some(input) = work.open.remove(id) else {
            return false;
        };
        let counts = ok && !moves_on_its_own(&input);
        if counts {
            work.finished.push(work.current.clone());
        }
        counts
    }

    /// Forget `agent`'s open calls: its stream started over, so they get
    /// no result.
    pub(crate) fn drop_open(&self, agent: AgentId) {
        if let Some(work) = self.members().get_mut(&agent) {
            work.open.clear();
        }
    }

    /// The share of the step under way of the plan at `path`, whose
    /// steps are `steps`, for `agent`; and whether it differs from the
    /// last one.
    pub(crate) fn share(
        &self,
        agent: AgentId,
        path: &str,
        steps: &[TodoView],
    ) -> (Option<StepShare>, bool) {
        let mut members = self.members();
        let work = members.entry(agent).or_default();
        if work.path.as_deref().is_some_and(|was| was != path) {
            // The row still shows the old plan's share until this look.
            let last = work.last;
            *work = MemberWork {
                last,
                ..MemberWork::default()
            };
        }
        work.path = Some(path.to_string());
        let under_way = step_under_way(steps);
        work.current = under_way.as_ref().map(|(_, id)| id.clone());
        let share = under_way.and_then(|(at, id)| work.share_of(at, &id));
        let moved = share != work.last;
        work.last = share;
        (share, moved)
    }

    /// The share the last look at `agent`'s plan found, if that plan is
    /// the one at `path`, whose steps are `steps`, and its step is still
    /// the one under way. Unlike [`Self::share`] it changes nothing, so
    /// a row drawn again for another reason does not take a move from
    /// the next look.
    pub(crate) fn last(&self, agent: AgentId, path: &str, steps: &[TodoView]) -> Option<StepShare> {
        let members = self.members();
        let work = members.get(&agent)?;
        let share = work.last.filter(|_| work.path.as_deref() == Some(path))?;
        let (at, _) = step_under_way(steps)?;
        (at + 1 == share.step).then_some(share)
    }
}

impl MemberWork {
    /// The share of step `id`, at `at` among the plan's steps from 0,
    /// as the step under way; raises the highest shown for it.
    fn share_of(&mut self, at: usize, id: &str) -> Option<StepShare> {
        for step in &mut self.finished {
            step.get_or_insert_with(|| id.to_string());
        }
        let extras = self
            .extras
            .values()
            .filter(|extra| extra.step == id && extra.status != TodoStatus::Cancelled);
        let extras_done = extras
            .clone()
            .filter(|extra| extra.status == TodoStatus::Completed)
            .count();
        let calls_done = self
            .finished
            .iter()
            .filter(|step| step.as_deref() == Some(id))
            .count();
        let done = extras_done + calls_done;
        let units = extras.count() + calls_done + self.open.len();
        let percent = percent_of(done, units + 1);
        let shown = self.shown.entry(id.to_string()).or_default();
        *shown = (*shown).max(percent);
        (*shown > 0).then_some(StepShare {
            step: at + 1,
            percent: *shown,
        })
    }
}

/// `done` of `of` in whole percent, rounded down, at most 99.
fn percent_of(done: usize, of: usize) -> u8 {
    let percent = done.saturating_mul(100) / of.max(1);
    u8::try_from(percent.min(99)).unwrap_or(99)
}

/// The step under way among `steps`, with its place from 0 and its id:
/// the first in progress, else the first still open.
pub(crate) fn step_under_way(steps: &[TodoView]) -> Option<(usize, String)> {
    let at = steps
        .iter()
        .position(|step| step.state == TodoState::InProgress)
        .or_else(|| steps.iter().position(|step| !step.state.is_closed()))?;
    let step = steps.get(at)?;
    let id = step.id.clone().unwrap_or_else(|| step.content.clone());
    Some((at, id))
}

/// Whether `item` is one of `steps`, by id or by content.
fn is_step(steps: &[TodoView], item: &TodoItem) -> bool {
    steps.iter().any(|step| {
        step.id.as_deref() == Some(item.id.as_str()) || step.content.trim() == item.content.trim()
    })
}

/// Whether a `task` call with `input` moves on without counting as
/// sub-work done when it returns: it names a todo, which moves itself,
/// or it is detached, so it returns before its work is done. Input that
/// can't be read is a plain call.
fn moves_on_its_own(input: &str) -> bool {
    let Ok(args) = serde_json::from_str::<serde_json::Value>(input) else {
        return false;
    };
    let text = |key: &str| args.get(key).and_then(serde_json::Value::as_str);
    let names_todo = text("todo_id").is_some_and(|id| !id.trim().is_empty());
    names_todo || text("spawn_mode") == Some("detached")
}

#[cfg(test)]
mod tests;
