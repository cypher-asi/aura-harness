//! The sidekick's edits to its note, as textcat's `edit_file` tool has
//! them: `str_replace` (one exact match), `replace_all` (every match) and
//! `append`. None takes a path: the chat's note is the target. Each is
//! worked out against the note's current text and becomes [`TextEdit`]s
//! the editor applies as one undo step.

use crate::edit::TextEdit;
use crate::limits::EDIT_LIMIT_BYTES;
use serde::{Deserialize, Serialize};

/// One edit the sidekick asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum EditOp {
    /// Replace the one occurrence of `old_str` with `new_str`
    StrReplace {
        /// Text that occurs exactly once
        old_str: String,
        /// What replaces it
        new_str: String,
    },
    /// Replace every occurrence of `old_str` with `new_str`
    ReplaceAll {
        /// Text that occurs at least once
        old_str: String,
        /// What replaces it
        new_str: String,
    },
    /// Add `text` at the end, on a line of its own
    Append {
        /// What to add
        text: String,
    },
}

/// Why an edit can't be made. The message goes back to the model, so it
/// says what to do instead.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditOpError {
    /// `old_str` was empty.
    #[error("old_str is empty: quote the exact text to replace")]
    EmptyAnchor,
    /// `old_str` isn't in the note.
    #[error("old_str was not found in the note: read it again and quote its text exactly")]
    NotFound,
    /// `old_str` occurs more than once, for `str_replace`.
    #[error("old_str occurs {0} times: quote more of the text around it so it occurs once, or use replace_all")]
    Ambiguous(usize),
    /// The note would grow past [`EDIT_LIMIT_BYTES`].
    #[error("the note would be {0} bytes, over the {EDIT_LIMIT_BYTES}-byte limit for edits")]
    TooLarge(usize),
}

/// The edits `op` makes to `text`, sorted and apart.
///
/// # Errors
/// [`EditOpError`], with nothing changed.
pub fn plan(text: &str, op: &EditOp) -> Result<Vec<TextEdit>, EditOpError> {
    let edits = match op {
        EditOp::StrReplace { old_str, new_str } => {
            let found = matches(text, old_str)?;
            if found.len() > 1 {
                return Err(EditOpError::Ambiguous(found.len()));
            }
            found
                .into_iter()
                .map(|at| TextEdit::replace(at..at + old_str.len(), new_str.clone()))
                .collect()
        }
        EditOp::ReplaceAll { old_str, new_str } => matches(text, old_str)?
            .into_iter()
            .map(|at| TextEdit::replace(at..at + old_str.len(), new_str.clone()))
            .collect(),
        EditOp::Append { text: added } => vec![append(text, added)],
    };
    let grown: usize = edits
        .iter()
        .map(|edit| edit.insert.len())
        .sum::<usize>()
        .saturating_add(text.len())
        .saturating_sub(edits.iter().map(|edit| edit.range.len()).sum());
    if grown > EDIT_LIMIT_BYTES {
        return Err(EditOpError::TooLarge(grown));
    }
    Ok(edits)
}

fn matches(text: &str, needle: &str) -> Result<Vec<usize>, EditOpError> {
    if needle.is_empty() {
        return Err(EditOpError::EmptyAnchor);
    }
    let found: Vec<usize> = text.match_indices(needle).map(|(at, _)| at).collect();
    if found.is_empty() {
        return Err(EditOpError::NotFound);
    }
    Ok(found)
}

fn append(text: &str, added: &str) -> TextEdit {
    let mut insert = String::with_capacity(added.len() + 2);
    if !text.is_empty() && !text.ends_with('\n') {
        insert.push('\n');
    }
    insert.push_str(added);
    if !added.ends_with('\n') {
        insert.push('\n');
    }
    TextEdit::insert(text.len(), insert)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::apply_edits;

    fn run(text: &str, op: &EditOp) -> Result<String, EditOpError> {
        plan(text, op).map(|edits| apply_edits(text, &edits).unwrap())
    }

    fn replace(old: &str, new: &str) -> EditOp {
        EditOp::StrReplace {
            old_str: old.into(),
            new_str: new.into(),
        }
    }

    #[test]
    fn str_replace_needs_exactly_one_match() {
        assert_eq!(run("a b c", &replace("b", "B")).unwrap(), "a B c");
        assert_eq!(
            run("a b b", &replace("b", "B")),
            Err(EditOpError::Ambiguous(2))
        );
        assert_eq!(run("a b c", &replace("x", "B")), Err(EditOpError::NotFound));
        assert_eq!(
            run("a b c", &replace("", "B")),
            Err(EditOpError::EmptyAnchor)
        );
    }

    #[test]
    fn replace_all_replaces_every_match() {
        let op = EditOp::ReplaceAll {
            old_str: "é".into(),
            new_str: "e".into(),
        };
        assert_eq!(run("café é", &op).unwrap(), "cafe e");
    }

    #[test]
    fn append_puts_text_on_a_line_of_its_own() {
        let op = EditOp::Append {
            text: "- new".into(),
        };
        for (before, after) in [("", "- new\n"), ("a", "a\n- new\n"), ("a\n", "a\n- new\n")] {
            assert_eq!(run(before, &op).unwrap(), after);
        }
    }

    #[test]
    fn edits_past_the_size_limit_are_refused() {
        let op = EditOp::Append {
            text: "x".repeat(EDIT_LIMIT_BYTES),
        };
        assert!(matches!(run("a", &op), Err(EditOpError::TooLarge(_))));
    }

    #[test]
    fn ops_read_from_the_tool_call_json() {
        let json = r#"{"command":"str_replace","old_str":"a","new_str":"b"}"#;
        assert_eq!(
            serde_json::from_str::<EditOp>(json).unwrap(),
            replace("a", "b")
        );
    }
}
