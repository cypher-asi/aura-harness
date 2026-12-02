//! The lines that move a todo on from outside its agent's own
//! `todo_write` calls, and the proof they leave on it.
//!
//! - A report (`<task_report todo_id="t1" ok="true" pushed="aura/x"/>`)
//!   arrives when the agent a todo was handed to finishes: done (`ok`)
//!   closes the todo with a [`TodoProof::Reported`] naming the branches it
//!   pushed for it, else it is pending again. `pushed=""` says it pushed
//!   nothing; a report without `pushed` could not read what it pushed,
//!   and proves nothing on its own.
//! - A landing (`<queue_landed branch="aura/x" merge="abc"/>`) arrives
//!   when the merge queue lands a branch: a todo reported with that
//!   branch gets a [`TodoProof::Landed`].
//!
//! Both are plain lines of a prompt, so a list rebuilt from the
//! conversation ([`apply_reports`] over each message) ends as the live
//! one did.

use super::{TodoItem, TodoProof, TodoStatus};

const TASK_REPORT_OPEN: &str = "<task_report todo_id=\"";
const QUEUE_LANDED_OPEN: &str = "<queue_landed";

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
/// a turn whose request was neither failed nor stopped. A todo reported
/// with a push that hasn't landed keeps waiting for the landing. Returns
/// whether any changed.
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
/// its proof (`None`: not known, so the report alone proves nothing), else
/// pending again for the lead to plan anew; its assignee stays.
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
    let proof = TodoProof::Reported {
        pushed: pushed.map(<[String]>::to_vec),
    };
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

/// `current` with every todo reported with branch `branch` proved by its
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

/// `current` after the report and landing lines in `text`, in order;
/// `None` when they change nothing.
#[must_use]
pub fn apply_reports(current: &[TodoItem], text: &str) -> Option<Vec<TodoItem>> {
    let mut next: Option<Vec<TodoItem>> = None;
    for line in text.lines() {
        let list = next.as_deref().unwrap_or(current);
        let changed = if let Some(report) = report_in(line) {
            report_task(list, &report.id, report.ok, report.pushed.as_deref())
        } else if let Some((branch, merge)) = landing_in(line) {
            land_branch(list, &branch, &merge)
        } else {
            None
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
mod tests {
    use super::*;

    fn item(id: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            id: id.into(),
            content: id.into(),
            status,
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
        }
    }

    #[test]
    fn a_todo_marked_completed_in_a_turn_that_ended_well_is_proved() {
        let unlanded = TodoItem {
            proof: Some(TodoProof::Reported {
                pushed: Some(vec!["aura/a".into()]),
            }),
            ..item("shipped", TodoStatus::Completed)
        };
        let mut todos = vec![
            item("answered", TodoStatus::Completed),
            item("open", TodoStatus::InProgress),
            item("dropped", TodoStatus::Cancelled),
            unlanded.clone(),
        ];
        assert!(prove_marked(&mut todos));
        assert_eq!(todos[0].proof, Some(TodoProof::Marked));
        assert_eq!(todos[1].proof, None);
        assert_eq!(todos[2].proof, None);
        assert_eq!(todos[3], unlanded, "still waits for its landing");
        assert!(!prove_marked(&mut todos), "once");
    }

    #[test]
    fn a_report_line_round_trips_with_its_pushes() {
        let pushed = vec!["aura/a-rus1".to_string(), "aura/b \"x\"".to_string()];
        let line = task_report_line("t\"1", true, Some(&pushed));
        assert_eq!(
            line,
            r#"<task_report todo_id="t1" ok="true" pushed="aura/a-rus1 aura/bx"/>"#
        );
        assert_eq!(
            task_reports(&line),
            [TaskReport {
                id: "t1".into(),
                ok: true,
                pushed: Some(vec!["aura/a-rus1".into(), "aura/bx".into()]),
            }]
        );
        let none = task_report_line("t2", true, Some(&[]));
        assert_eq!(none, r#"<task_report todo_id="t2" ok="true" pushed=""/>"#);
        assert_eq!(task_reports(&none)[0].pushed, Some(Vec::new()));
        let unread = task_report_line("t3", true, None);
        assert_eq!(unread, r#"<task_report todo_id="t3" ok="true"/>"#);
        assert_eq!(task_reports(&unread)[0].pushed, None);
    }

    #[test]
    fn a_done_report_without_code_proves_its_todo() {
        let list = [item("1", TodoStatus::InProgress)];
        let done = report_task(&list, "1", true, Some(&[])).unwrap();
        assert_eq!(done[0].status, TodoStatus::Completed);
        assert!(done[0].proof.as_ref().is_some_and(TodoProof::is_verified));

        let failed = report_task(&list, "1", false, Some(&[])).unwrap();
        assert_eq!(failed[0].status, TodoStatus::Pending);
        assert_eq!(failed[0].proof, None);
    }

    #[test]
    fn an_ok_report_whose_pushes_could_not_be_read_proves_nothing() {
        let list = [item("1", TodoStatus::InProgress)];
        let mut after = apply_reports(&list, &task_report_line("1", true, None)).unwrap();
        assert_eq!(after[0].status, TodoStatus::Completed);
        assert_eq!(after[0].proof, Some(TodoProof::Reported { pushed: None }));
        assert!(!after[0].proof.as_ref().is_some_and(TodoProof::is_verified));
        assert!(
            !prove_marked(&mut after),
            "its turn ending proves it no more"
        );
        let landed = apply_reports(&after, &queue_landed_line("aura/x", "m"));
        assert!(landed.is_none(), "no branch to land");
    }

    #[test]
    fn a_todo_the_lead_closed_takes_a_later_reports_proof_only() {
        let closed = [item("1", TodoStatus::Completed)];
        let none = Some(&[][..]);
        let proved = report_task(&closed, "1", true, none).unwrap();
        assert!(proved[0].proof.is_some());
        assert!(report_task(&proved, "1", true, none).is_none());
        assert!(report_task(&closed, "1", false, none).is_none());
        assert!(report_task(&[item("2", TodoStatus::Cancelled)], "2", true, none).is_none());
    }

    #[test]
    fn a_todo_whose_push_landed_is_proved_by_the_landing() {
        let list = [
            item("1", TodoStatus::InProgress),
            item("2", TodoStatus::Completed),
        ];
        let text = format!(
            "{}\nMerge queue: q1 landed\n{}",
            task_report_line("1", true, Some(&["aura/fix-rus1".into()])),
            queue_landed_line("aura/fix-rus1", "abc123")
        );
        let after = apply_reports(&list, &text).unwrap();
        assert_eq!(
            after[0].proof,
            Some(TodoProof::Landed {
                merge: "abc123".into()
            })
        );
        assert_eq!(after[1].proof, None, "closed by its lead: no evidence");
        assert!(apply_reports(&after, &queue_landed_line("aura/other", "f")).is_none());
        assert_eq!(
            queue_landings(&queue_landed_line("aura/x", "m")),
            [("aura/x".to_string(), "m".to_string())]
        );
    }

    #[test]
    fn a_pushed_report_proves_nothing_until_it_lands() {
        let list = [item("1", TodoStatus::InProgress)];
        let line = task_report_line("1", true, Some(&["aura/fix-rus1".into()]));
        let after = apply_reports(&list, &line).unwrap();
        assert_eq!(after[0].status, TodoStatus::Completed);
        assert!(!after[0].proof.as_ref().is_some_and(TodoProof::is_verified));
    }
}
