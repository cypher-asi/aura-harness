//! The lines that move a todo on from outside its agent's own
//! `todo_write` calls, and the proof they leave on it.
//!
//! - A report (`<task_report todo_id="t1" ok="true" pushed="aura/x"/>`)
//!   arrives when the agent a todo was handed to finishes: done (`ok`)
//!   completes the todo, [`TodoProof::Shipped`] with the branches it
//!   pushed for it, else it is pending again. `pushed=""` says it pushed
//!   nothing; a report without `pushed` could not read what it pushed,
//!   and proves nothing on its own.
//! - A landing (`<queue_landed branch="aura/x" merge="abc"/>`) arrives
//!   when the merge queue lands a branch: a todo shipped with that branch
//!   gets a [`TodoProof::Landed`].
//! - A failure (`<queue_failed branch="aura/x" id="q830"/>`) arrives when
//!   the queue's merge of a branch really failed (not cancelled, not
//!   replaced by a later push): a todo shipped with it is pending again,
//!   its proof gone, for the lead to hand out anew.
//! - A cancel (`<task_cancelled todo_id="t1"/>`) arrives when the user
//!   cancelled the work handed out for a todo before any of it was built
//!   (a `/plan` plan they declined): the todo is cancelled.
//! - The user's own changes, a todo deleted or reworded by hand
//!   ([`super::by_user`]).
//!
//! Both are plain lines of a prompt, so a list rebuilt from the
//! conversation ([`apply_reports`] over each message) ends as the live
//! one did.

use super::{TodoItem, TodoProof, TodoStatus};

const TASK_REPORT_OPEN: &str = "<task_report todo_id=\"";
const QUEUE_LANDED_OPEN: &str = "<queue_landed";
const QUEUE_FAILED_OPEN: &str = "<queue_failed";
const TASK_CANCELLED_OPEN: &str = "<task_cancelled todo_id=\"";

/// What a report line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskReport {
    /// The todo it is for
    pub id: String,
    /// Whether the agent finished the work
    pub ok: bool,
    /// The branches the agent pushed for it; `None` when they could not
    /// be read
    pub pushed: Option<Vec<String>>,
}

/// Prove each of `todos` the agent marked completed without other evidence
/// by its turn having ended well ([`TodoProof::Marked`]): call it only for
/// a turn whose request was neither failed nor stopped. A todo with a
/// proof keeps it. Returns whether any changed.
pub fn prove_marked(todos: &mut [TodoItem]) -> bool {
    let mut changed = false;
    for todo in todos
        .iter_mut()
        .filter(|todo| todo.status == TodoStatus::Completed && todo.proof.is_none())
    {
        todo.proof = Some(TodoProof::Marked);
        changed = true;
    }
    changed
}

/// `current` with todo `id` done when its agent reported back having
/// finished (`ok`), with the report and the branches `pushed` for it as
/// its proof ([`TodoProof::reported`]; `None`: not known, so the report
/// alone proves nothing), else pending again for the lead to plan anew;
/// its assignee stays.
/// A todo the lead closed already only takes the proof of a done report.
/// `None` when nothing changes.
#[must_use]
pub fn report_task(
    current: &[TodoItem],
    id: &str,
    ok: bool,
    pushed: Option<&[String]>,
) -> Option<Vec<TodoItem>> {
    let mut next = current.to_vec();
    let item = next.iter_mut().find(|item| item.id == id)?;
    let proof = TodoProof::reported(pushed.map(<[String]>::to_vec));
    if item.status.is_open() {
        item.status = if ok {
            TodoStatus::Completed
        } else {
            TodoStatus::Pending
        };
        item.proof = ok.then_some(proof);
    } else if ok && item.status == TodoStatus::Completed && item.proof.is_none() {
        item.proof = Some(proof);
    } else {
        return None;
    }
    Some(next)
}

/// `current` with every todo shipped with branch `branch` proved by its
/// landing as `merge`; `None` when there is none.
#[must_use]
pub fn land_branch(current: &[TodoItem], branch: &str, merge: &str) -> Option<Vec<TodoItem>> {
    let mut next = current.to_vec();
    let mut changed = false;
    for item in &mut next {
        let Some(proof) = item.proof.take() else {
            continue;
        };
        let landed = proof.clone().landed(branch, merge);
        changed |= landed != proof;
        item.proof = Some(landed);
    }
    changed.then_some(next)
}

/// `current` with every done todo shipped with branch `branch` pending
/// again, its proof gone, as the queue's merge of it failed; `None` when
/// there is none.
#[must_use]
pub fn fail_branch(current: &[TodoItem], branch: &str) -> Option<Vec<TodoItem>> {
    let mut next = current.to_vec();
    let mut changed = false;
    for item in &mut next {
        let shipped = item.proof.as_ref().is_some_and(|proof| proof.names(branch));
        if shipped && item.status == TodoStatus::Completed {
            item.status = TodoStatus::Pending;
            item.proof = None;
            changed = true;
        }
    }
    changed.then_some(next)
}

/// `current` after the report, landing and failure lines in `text`, in
/// order; `None` when they change nothing.
#[must_use]
pub fn apply_reports(current: &[TodoItem], text: &str) -> Option<Vec<TodoItem>> {
    let mut next: Option<Vec<TodoItem>> = None;
    for line in text.lines() {
        let list = next.as_deref().unwrap_or(current);
        let changed = if let Some(report) = report_in(line) {
            report_task(list, &report.id, report.ok, report.pushed.as_deref())
        } else if let Some((branch, merge)) = landing_in(line) {
            land_branch(list, &branch, &merge)
        } else if let Some((branch, _)) = failure_in(line) {
            fail_branch(list, &branch)
        } else if let Some(id) = cancel_in(line) {
            cancel_task(list, &id)
        } else {
            super::by_user::apply_user_line(list, line)
        };
        if changed.is_some() {
            next = changed;
        }
    }
    next
}

/// The line a report carries so its todo is updated when the report
/// arrives: `<task_report todo_id="t1" ok="true" pushed=""/>`, naming the
/// branches `pushed` for it (`pushed="aura/a aura/b"`), or without
/// `pushed` when they could not be read (`None`).
#[must_use]
pub fn task_report_line(id: &str, ok: bool, pushed: Option<&[String]>) -> String {
    let id = unquoted(id);
    let Some(pushed) = pushed else {
        return format!("{TASK_REPORT_OPEN}{id}\" ok=\"{ok}\"/>");
    };
    let pushed: Vec<String> = pushed
        .iter()
        .map(|branch| unquoted(branch).replace(char::is_whitespace, ""))
        .filter(|branch| !branch.is_empty())
        .collect();
    let pushed = pushed.join(" ");
    format!("{TASK_REPORT_OPEN}{id}\" ok=\"{ok}\" pushed=\"{pushed}\"/>")
}

/// The reports of the [`task_report_line`]s in `text`.
#[must_use]
pub fn task_reports(text: &str) -> Vec<TaskReport> {
    text.lines().filter_map(report_in).collect()
}

/// What the report line for todo `id` in `text`, a `task` call's result,
/// says was pushed for it: `None` when there is no such line or it could
/// not tell, so the result alone proves nothing.
#[must_use]
pub fn reported_pushes(text: &str, id: &str) -> Option<Vec<String>> {
    task_reports(text)
        .into_iter()
        .rev()
        .find(|report| report.id == id)
        .and_then(|report| report.pushed)
}

/// The line that tells an agent branch `branch` landed as `merge`.
#[must_use]
pub fn queue_landed_line(branch: &str, merge: &str) -> String {
    format!(
        "{QUEUE_LANDED_OPEN} branch=\"{}\" merge=\"{}\"/>",
        unquoted(branch),
        unquoted(merge)
    )
}

/// The `(branch, merge)` of the [`queue_landed_line`]s in `text`.
#[must_use]
pub fn queue_landings(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(landing_in).collect()
}

/// The line that tells an agent the queue's merge of branch `branch`, as
/// entry `id`, failed for real: cancelled and replaced merges get none.
#[must_use]
pub fn queue_failed_line(branch: &str, id: &str) -> String {
    format!(
        "{QUEUE_FAILED_OPEN} branch=\"{}\" id=\"{}\"/>",
        unquoted(branch),
        unquoted(id)
    )
}

/// The `(branch, id)` of the [`queue_failed_line`]s in `text`.
#[must_use]
pub fn queue_failures(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(failure_in).collect()
}

/// The line that tells an agent the user cancelled the work for its todo
/// `id` before any of it was built: `<task_cancelled todo_id="t1"/>`.
#[must_use]
pub fn task_cancelled_line(id: &str) -> String {
    format!("{TASK_CANCELLED_OPEN}{}\"/>", unquoted(id))
}

/// `current` with todo `id` cancelled, when it is still open; `None` when
/// nothing changes.
#[must_use]
pub fn cancel_task(current: &[TodoItem], id: &str) -> Option<Vec<TodoItem>> {
    let mut next = current.to_vec();
    let item = next
        .iter_mut()
        .find(|item| item.id == id && item.status.is_open())?;
    item.status = TodoStatus::Cancelled;
    item.proof = None;
    Some(next)
}

fn cancel_in(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(TASK_CANCELLED_OPEN)?;
    let (id, _) = rest.split_once('"')?;
    Some(id.to_string()).filter(|id| !id.is_empty())
}

fn failure_in(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix(QUEUE_FAILED_OPEN)?;
    let branch = attribute(rest, "branch").filter(|b| !b.is_empty())?;
    let id = attribute(rest, "id").unwrap_or_default();
    Some((branch.to_string(), id.to_string()))
}

fn report_in(line: &str) -> Option<TaskReport> {
    let rest = line.trim().strip_prefix(TASK_REPORT_OPEN)?;
    let (id, rest) = rest.split_once('"')?;
    let ok = rest.trim_start().strip_prefix("ok=\"")?.starts_with("true");
    let pushed = attribute(rest, "pushed")
        .map(|pushed| pushed.split_whitespace().map(str::to_string).collect());
    Some(TaskReport {
        id: id.to_string(),
        ok,
        pushed,
    })
}

fn landing_in(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix(QUEUE_LANDED_OPEN)?;
    let branch = attribute(rest, "branch").filter(|b| !b.is_empty())?;
    let merge = attribute(rest, "merge").filter(|m| !m.is_empty())?;
    Some((branch.to_string(), merge.to_string()))
}

/// The value of attribute `name` in `rest`: what is between the quotes
/// after ` name="`.
fn attribute<'a>(rest: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let (_, value) = rest.split_once(&key)?;
    value.split_once('"').map(|(value, _)| value)
}

fn unquoted(text: &str) -> String {
    text.chars().filter(|c| *c != '"').collect()
}

#[cfg(test)]
mod tests;
