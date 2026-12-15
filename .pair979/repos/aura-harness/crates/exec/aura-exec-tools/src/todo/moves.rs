//! The lines that move a todo between channels, because the user sent it
//! to another channel from its right-click menu ("Send to channel"):
//!
//! - `<todo_moved todo_id="3" to="release"/>` closes todo `3` here: it
//!   is cancelled, its text ending ` (moved to #release)`, so the row
//!   stays on the list, marked, and nobody does it twice.
//! - `<todo_added content="Fix the parser"/>` puts a new pending item on
//!   the receiving list, under the next free numeric id.
//!
//! They are plain prompt lines as the hand edits are
//! ([`super::by_user`]), read by [`super::apply_reports`], so a running
//! loop, a list rebuilt from the conversation and a checkpoint all end
//! the same.

use super::by_user::{escaped, unescaped, unquoted};
use super::{TodoItem, TodoStatus};

const TODO_MOVED_OPEN: &str = "<todo_moved todo_id=\"";
const TODO_ADDED_OPEN: &str = "<todo_added content=\"";

/// What follows a moved todo's text, before the channel's slug. The UI
/// reads it back (`aura_ui::events::moved_slug`), so the two must agree.
pub const MOVED_TO: &str = " (moved to #";

/// The text of todo `content` once moved to the channel `slug`.
#[must_use]
pub fn moved_content(content: &str, slug: &str) -> String {
    format!("{content}{MOVED_TO}{slug})")
}

/// What the source agent is told when the user moved its todo `id` to
/// channel `slug`: a sentence, then the line that closes it.
#[must_use]
pub fn todo_moved_note(id: &str, slug: &str) -> String {
    format!(
        "The user moved to-do {id} to channel #{slug} by hand; it is done there, don't do it here.\n\
         {TODO_MOVED_OPEN}{}\" to=\"{}\"/>",
        unquoted(id),
        unquoted(slug)
    )
}

/// What the receiving agent is told when the user moved a todo reading
/// `content` to it from channel `from` (`None`: from a chat of no
/// channel): a sentence, then the line that adds it to its list.
#[must_use]
pub fn todo_added_note(content: &str, from: Option<&str>) -> String {
    let from = from.map_or_else(|| "another chat".to_string(), |slug| format!("#{slug}"));
    format!(
        "The user moved a to-do here from {from}; it is on your list now, do it as any other.\n\
         {TODO_ADDED_OPEN}{}\"/>",
        escaped(content)
    )
}

/// `current` after a move line, when `line` is one and changes something.
pub(super) fn apply_move_line(current: &[TodoItem], line: &str) -> Option<Vec<TodoItem>> {
    if let Some((id, slug)) = moved_in(line) {
        return move_out(current, &id, &slug);
    }
    added_in(line).and_then(|content| add_todo(current, &content))
}

/// `current` with todo `id` cancelled and marked moved to `slug`; `None`
/// when there is no such todo or it moved already.
#[must_use]
pub fn move_out(current: &[TodoItem], id: &str, slug: &str) -> Option<Vec<TodoItem>> {
    let mut next = current.to_vec();
    let item = next
        .iter_mut()
        .find(|item| item.id == id && !item.content.contains(MOVED_TO))?;
    item.status = TodoStatus::Cancelled;
    item.content = moved_content(&item.content, slug);
    Some(next)
}

/// `current` with a pending item reading `content`, trimmed, under the
/// next free numeric id; `None` for an empty text.
#[must_use]
pub fn add_todo(current: &[TodoItem], content: &str) -> Option<Vec<TodoItem>> {
    let content = content.trim();
    if content.is_empty() {
        return None;
    }
    let mut next = current.to_vec();
    next.push(TodoItem {
        id: next_id(current),
        content: content.to_string(),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    });
    Some(next)
}

/// One past the highest numeric id of `current`, or past its length when
/// that is higher, so a new item never takes an id the list has.
fn next_id(current: &[TodoItem]) -> String {
    let highest = (current.iter())
        .filter_map(|item| item.id.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let mut id = highest.max(current.len() as u64) + 1;
    while current.iter().any(|item| item.id == id.to_string()) {
        id += 1;
    }
    id.to_string()
}

fn moved_in(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix(TODO_MOVED_OPEN)?;
    let (id, rest) = rest.split_once('"')?;
    let slug = rest.trim_start().strip_prefix("to=\"")?;
    let (slug, _) = slug.split_once('"')?;
    (!id.is_empty() && !slug.is_empty()).then(|| (id.to_string(), slug.to_string()))
}

fn added_in(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(TODO_ADDED_OPEN)?;
    let (content, _) = rest.split_once('"')?;
    Some(unescaped(content))
}

#[cfg(test)]
mod tests {
    use super::super::apply_reports;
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
    fn a_moved_note_cancels_the_todo_and_marks_where_it_went() {
        let list = vec![todo("1", "Parse"), todo("2", "Test")];
        let next = apply_reports(&list, &todo_moved_note("2", "release"));
        let mut moved = todo("2", "Test (moved to #release)");
        moved.status = TodoStatus::Cancelled;
        assert_eq!(next, Some(vec![todo("1", "Parse"), moved.clone()]));
        // Moving it again changes nothing.
        let again = apply_reports(&[moved], &todo_moved_note("2", "other"));
        assert_eq!(again, None);
    }

    #[test]
    fn an_added_note_puts_the_todo_on_the_list_under_a_new_id() {
        let list = vec![todo("1", "Parse"), todo("7", "Test")];
        let note = todo_added_note("Fix \"the\" A&B case", Some("general"));
        let next = apply_reports(&list, &note);
        assert_eq!(
            next,
            Some(vec![
                todo("1", "Parse"),
                todo("7", "Test"),
                todo("8", "Fix \"the\" A&B case")
            ])
        );
        assert_eq!(
            apply_reports(&[], &todo_added_note("First", None)),
            Some(vec![todo("1", "First")])
        );
    }

    #[test]
    fn unknown_ids_and_empty_texts_change_nothing() {
        let list = vec![todo("1", "Parse")];
        for line in [todo_moved_note("9", "release"), todo_added_note("  ", None)] {
            assert_eq!(apply_reports(&list, &line), None, "{line}");
        }
    }
}
