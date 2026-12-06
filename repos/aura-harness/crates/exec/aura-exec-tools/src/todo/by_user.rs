//! The lines that change a todo because the user changed it by hand,
//! from the to-do drawer's right-click menu:
//!
//! - `<todo_deleted todo_id="3"/>` takes todo `3` off the list.
//! - `<todo_edited todo_id="3" content="New text"/>` rewords it. The
//!   content is one line: `&` and `"` are written `&amp;` and `&quot;`,
//!   and line breaks become spaces.
//!
//! They are plain lines of a prompt, as the reports are
//! ([`super::apply_reports`] reads them too), so a running loop, a list
//! rebuilt from the conversation and a checkpoint all end the same.

use super::TodoItem;

const TODO_DELETED_OPEN: &str = "<todo_deleted todo_id=\"";
const TODO_EDITED_OPEN: &str = "<todo_edited todo_id=\"";

/// What the user did to a todo by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserEdit<'a> {
    /// Took it off the list
    Delete,
    /// Gave it this text
    Reword(&'a str),
}

/// The line that takes todo `id` off the list: `<todo_deleted todo_id="3"/>`.
#[must_use]
pub fn todo_deleted_line(id: &str) -> String {
    format!("{TODO_DELETED_OPEN}{}\"/>", unquoted(id))
}

/// The line that gives todo `id` the text `content`, on one line.
#[must_use]
pub fn todo_edited_line(id: &str, content: &str) -> String {
    format!(
        "{TODO_EDITED_OPEN}{}\" content=\"{}\"/>",
        unquoted(id),
        escaped(content)
    )
}

/// What the agent is told of `edit` to its todo `id`: a sentence, then the
/// line that applies it.
#[must_use]
pub fn user_edit_note(id: &str, edit: UserEdit<'_>) -> String {
    match edit {
        UserEdit::Delete => format!(
            "The user deleted to-do {id} from your list by hand; don't do it.\n{}",
            todo_deleted_line(id)
        ),
        UserEdit::Reword(content) => format!(
            "The user reworded to-do {id} on your list by hand; do it as it reads now.\n{}",
            todo_edited_line(id, content)
        ),
    }
}

/// `current` after the user's change on `line`, when it is one and changes
/// something: an unknown id, an empty text or the text it has already
/// change nothing.
pub(super) fn apply_user_line(current: &[TodoItem], line: &str) -> Option<Vec<TodoItem>> {
    if let Some(id) = deleted_in(line) {
        return delete_todo(current, &id);
    }
    if let Some(next) = super::moves::apply_move_line(current, line) {
        return Some(next);
    }
    let (id, content) = edited_in(line)?;
    reword_todo(current, &id, &content)
}

/// `current` without todo `id`; `None` when it has no such todo.
#[must_use]
pub fn delete_todo(current: &[TodoItem], id: &str) -> Option<Vec<TodoItem>> {
    let at = current.iter().position(|item| item.id == id)?;
    let mut next = current.to_vec();
    next.remove(at);
    Some(next)
}

/// `current` with todo `id` reading `content`, trimmed; `None` when there
/// is no such todo, the text is empty or it reads so already.
#[must_use]
pub fn reword_todo(current: &[TodoItem], id: &str, content: &str) -> Option<Vec<TodoItem>> {
    let content = content.trim();
    if content.is_empty() {
        return None;
    }
    let mut next = current.to_vec();
    let item = next
        .iter_mut()
        .find(|item| item.id == id && item.content != content)?;
    content.clone_into(&mut item.content);
    Some(next)
}

fn deleted_in(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(TODO_DELETED_OPEN)?;
    let (id, _) = rest.split_once('"')?;
    Some(id.to_string()).filter(|id| !id.is_empty())
}

fn edited_in(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix(TODO_EDITED_OPEN)?;
    let (id, rest) = rest.split_once('"')?;
    let content = rest.trim_start().strip_prefix("content=\"")?;
    let (content, _) = content.split_once('"')?;
    (!id.is_empty()).then(|| (id.to_string(), unescaped(content)))
}

/// `text` on one line, with `&` and `"` written as entities.
pub(super) fn escaped(text: &str) -> String {
    let one_line: Vec<&str> = text.lines().map(str::trim).collect();
    one_line
        .join(" ")
        .trim()
        .replace('&', "&amp;")
        .replace('"', "&quot;")
}

pub(super) fn unescaped(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&amp;", "&")
}

pub(super) fn unquoted(text: &str) -> String {
    text.chars().filter(|c| *c != '"').collect()
}

#[cfg(test)]
mod tests {
    use super::super::{apply_reports, TodoStatus};
    use super::*;

    fn todo(id: &str, content: &str) -> TodoItem {
        TodoItem {
            id: id.to_string(),
            content: content.to_string(),
            status: TodoStatus::Pending,
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        }
    }

    #[test]
    fn an_edited_line_reads_back_its_text_on_one_line() {
        let text = "Fix \"the\" A&B &quot; case\nand the rest";
        let line = todo_edited_line("t1", text);
        assert!(!line.contains('\n'));
        assert_eq!(
            edited_in(&line),
            Some((
                "t1".to_string(),
                "Fix \"the\" A&B &quot; case and the rest".to_string()
            ))
        );
    }

    #[test]
    fn a_note_deletes_and_rewords_through_apply_reports() {
        let list = vec![todo("1", "Parse"), todo("2", "Test")];
        let deleted = apply_reports(&list, &user_edit_note("1", UserEdit::Delete));
        assert_eq!(deleted, Some(vec![todo("2", "Test")]));
        let note = user_edit_note("2", UserEdit::Reword("Test \"all\" of it"));
        let reworded = apply_reports(&list, &note);
        assert_eq!(
            reworded,
            Some(vec![todo("1", "Parse"), todo("2", "Test \"all\" of it")])
        );
    }

    #[test]
    fn unknown_ids_empty_and_unchanged_text_change_nothing() {
        let list = vec![todo("1", "Parse")];
        for line in [
            todo_deleted_line("9"),
            todo_edited_line("9", "Other"),
            todo_edited_line("1", "Parse"),
            todo_edited_line("1", "  "),
        ] {
            assert_eq!(apply_reports(&list, &line), None, "{line}");
        }
    }
}
