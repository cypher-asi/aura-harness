//! Agents' names in the chat's text. Only a name that could not be an
//! ordinary word is looked for: one with a letter and a digit in it, such
//! as `rust-engineer #401` or `Agent 2`. It is matched as written, and
//! only where it stands apart from the words around it.

use std::ops::Range;

/// Fewest characters a name is looked for with.
const SHORTEST_NAME: usize = 4;

/// Whether `name` is distinctive enough to find in prose.
pub(super) fn is_distinctive(name: &str) -> bool {
    name.chars().count() >= SHORTEST_NAME
        && name.chars().any(|c| c.is_ascii_digit())
        && name.chars().any(char::is_alphabetic)
        && name.trim() == name
}

/// Where each of `names` (name and agent id) stands in `text`.
pub(super) fn names_in<'a>(
    names: &'a [(String, String)],
    text: &str,
) -> Vec<(Range<usize>, &'a str)> {
    let mut found = Vec::new();
    for (name, id) in names {
        for (start, _) in text.match_indices(name.as_str()) {
            let end = start + name.len();
            if stands_apart(text, start..end) {
                found.push((start..end, id.as_str()));
            }
        }
    }
    found
}

/// Whether `range` of `text` has no letter, digit or `_` either side.
fn stands_apart(text: &str, range: Range<usize>) -> bool {
    let joins = |c: char| c.is_alphanumeric() || c == '_';
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    !before.is_some_and(joins) && !after.is_some_and(joins)
}

/// `found` in order, with any range overlapping one kept before it
/// dropped; of two starting together, the longer is kept.
pub(super) fn longest_first(mut found: Vec<(Range<usize>, &str)>) -> Vec<(Range<usize>, &str)> {
    found.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    let mut kept: Vec<(Range<usize>, &str)> = Vec::with_capacity(found.len());
    for (range, id) in found {
        if kept.last().is_none_or(|(last, _)| range.start >= last.end) {
            kept.push((range, id));
        }
    }
    kept
}
