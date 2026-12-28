//! The member an `assign` call gave a todo to, read back from the call's
//! result.
//!
//! A coordinator starts a new member from a permanent agent (`agent:
//! "rust-engineer"`), so the call itself only names the role, which every
//! instance of it shares. The member's code is known once the call
//! returns: its result starts [`ASSIGNED_TO`] then `CODE (name)`. The
//! todo is given to that code, so it names one agent.

use super::{task_todo, TodoItem, ASSIGN_TOOL_NAME};

/// How a successful `assign` result starts, followed by the member as
/// `CODE (name)`, or its name alone when it has no code. The `assign`
/// tool writes it and [`assigned_member`] reads it.
pub const ASSIGNED_TO: &str = "Assigned to ";

/// The code of the member an `assign` call's `result` names: the word
/// after [`ASSIGNED_TO`], when it is a code (ASCII letters and digits)
/// followed by its name in parentheses and then the status in its own,
/// as `CODE (name) (status)`. A member with no code is `name (status)`,
/// so one parenthesis after the word is no code. `None` for any other
/// text.
#[must_use]
pub fn assigned_member(result: &str) -> Option<&str> {
    let rest = result.trim_start().strip_prefix(ASSIGNED_TO)?;
    let (code, rest) = rest.split_once(" (")?;
    let (_, after_name) = rest.split_once(')')?;
    let is_code = !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric());
    (is_code && after_name.starts_with(" (")).then_some(code)
}

/// `current` with the todo an `assign` call to `tool` with `args` does
/// given to the member its `result` names by code. `None` when nothing
/// changes: another tool, no `todo_id`, a result naming no member, or a
/// todo already given to that code.
#[must_use]
pub fn name_assignee(
    current: &[TodoItem],
    tool: &str,
    args: &serde_json::Value,
    result: &str,
) -> Option<Vec<TodoItem>> {
    if tool != ASSIGN_TOOL_NAME {
        return None;
    }
    let (id, _) = task_todo(tool, args)?;
    // A cloud node serializes hub tool results as JSON, including a
    // successful assignment's plain-text receipt. Decode just that layer.
    let receipt = serde_json::from_str::<String>(result).ok();
    let code = assigned_member(receipt.as_deref().unwrap_or(result))?;
    let mut next = current.to_vec();
    let item = next.iter_mut().find(|item| item.id == id)?;
    if item.assignee.as_deref() == Some(code) {
        return None;
    }
    item.assignee = Some(code.to_string());
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::task::TASK_TOOL_NAME;
    use crate::todo::TodoStatus;
    use serde_json::json;

    const RESULT: &str =
        "Assigned to RUS282 (rust-engineer #282) (new member). Its report will arrive in your inbox.";

    fn listed() -> Vec<TodoItem> {
        vec![TodoItem {
            id: "rows".into(),
            content: "Queue rows open the agent".into(),
            status: TodoStatus::InProgress,
            assignee: Some("rust-engineer".into()),
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        }]
    }

    #[test]
    fn the_member_code_is_read_from_an_assign_result() {
        assert_eq!(assigned_member(RESULT), Some("RUS282"));
        assert_eq!(
            assigned_member("Assigned to Scout (new member). Its report."),
            None
        );
        assert_eq!(assigned_member("assign: name a member in `to`"), None);
        assert_eq!(assigned_member("Assigned to RUS-1 (x)."), None);
        assert_eq!(assigned_member(""), None);
    }

    #[test]
    fn an_assigned_todo_names_the_member_instead_of_its_role() {
        let args = json!({"agent": "rust-engineer", "todo_id": "rows"});
        let next = name_assignee(&listed(), ASSIGN_TOOL_NAME, &args, RESULT).unwrap();
        assert_eq!(next[0].assignee.as_deref(), Some("RUS282"));
        assert_eq!(next[0].status, TodoStatus::InProgress);
        assert_eq!(name_assignee(&next, ASSIGN_TOOL_NAME, &args, RESULT), None);
    }

    #[test]
    fn a_cloud_assignment_receipt_names_the_same_member() {
        let args = json!({"agent": "rust-engineer", "todo_id": "rows"});
        let receipt = json!(RESULT).to_string();
        let next = name_assignee(&listed(), ASSIGN_TOOL_NAME, &args, &receipt).unwrap();
        assert_eq!(next[0].assignee.as_deref(), Some("RUS282"));
    }

    #[test]
    fn other_calls_and_results_change_nothing() {
        let todo = json!({"agent": "rust-engineer", "todo_id": "rows"});
        let none = json!({"agent": "rust-engineer"});
        let missing = json!({"agent": "rust-engineer", "todo_id": "gone"});
        let failed = "assign: only a channel's coordinator assigns work";
        let cases = [
            (ASSIGN_TOOL_NAME, &todo, failed),
            (TASK_TOOL_NAME, &todo, RESULT),
            (ASSIGN_TOOL_NAME, &none, RESULT),
            (ASSIGN_TOOL_NAME, &missing, RESULT),
        ];
        for (tool, args, result) in cases {
            assert_eq!(
                name_assignee(&listed(), tool, args, result),
                None,
                "{tool} {args}"
            );
        }
    }
}
