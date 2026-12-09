//! Search in the Notes list: names and labels ranked against a query,
//! and the lines of a note that hold it. Matching ignores case.

use crate::markdown::text_lines;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// How well `candidate` matches `query`, higher is better; `None` when it
/// doesn't. An exact match beats a prefix, a prefix beats the start of a
/// later word, and that beats a match inside a word; shorter candidates
/// win ties.
#[must_use]
pub fn score(query: &str, candidate: &str) -> Option<u32> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    let lower = candidate.to_lowercase();
    let at = lower.find(&query)?;
    let rank: u32 = if lower == query {
        4000
    } else if at == 0 {
        3000
    } else if lower[..at].ends_with(|c: char| !c.is_alphanumeric()) {
        2000
    } else {
        1000
    };
    let shortness = 999_u32.saturating_sub(u32::try_from(lower.len()).unwrap_or(999));
    Some(rank + shortness)
}

/// A line of a note that holds the query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineHit {
    /// The 0-based line
    pub line: u32,
    /// The line's text, trimmed to at most [`SNIPPET_CHARS`] characters
    /// around the match
    pub snippet: String,
    /// The match's bytes in the note
    pub range: Range<usize>,
}

/// Longest snippet, in characters.
pub const SNIPPET_CHARS: usize = 120;

/// The first `limit` lines of `text` holding `query`.
#[must_use]
pub fn find_lines(text: &str, query: &str, limit: usize) -> Vec<LineHit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let needle = query.to_lowercase();
    let mut hits = Vec::new();
    for (line_no, start, line) in text_lines(text) {
        if hits.len() >= limit {
            break;
        }
        let Some(at) = find_ignoring_case(line, &needle) else {
            continue;
        };
        hits.push(LineHit {
            line: line_no,
            snippet: snippet(line, at.clone()),
            range: start + at.start..start + at.end,
        });
    }
    hits
}

/// The bytes of `line` matching `needle` (already lowercase), comparing
/// char by char so offsets stay right where lowercasing changes lengths.
fn find_ignoring_case(line: &str, needle: &str) -> Option<Range<usize>> {
    let wanted: Vec<char> = needle.chars().collect();
    let starts = line.char_indices().map(|(at, _)| at);
    for start in starts {
        let mut chars = line[start..].char_indices();
        let mut matched = 0;
        let mut end = start;
        for want in &wanted {
            let Some((offset, c)) = chars.next() else {
                break;
            };
            if c.to_lowercase().ne(want.to_lowercase()) {
                break;
            }
            matched += 1;
            end = start + offset + c.len_utf8();
        }
        if matched == wanted.len() {
            return Some(start..end);
        }
    }
    None
}

fn snippet(line: &str, at: Range<usize>) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= SNIPPET_CHARS {
        return trimmed.to_owned();
    }
    let before = line[..at.start].chars().count();
    let skip = before.saturating_sub(SNIPPET_CHARS / 3);
    let cut: String = line.chars().skip(skip).take(SNIPPET_CHARS).collect();
    format!("…{}…", cut.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_beats_prefix_beats_word_beats_inside() {
        let ranks: Vec<_> = ["plan", "plans", "my plan", "explanation"]
            .iter()
            .map(|c| score("Plan", c).unwrap())
            .collect();
        assert!(ranks.windows(2).all(|w| w[0] > w[1]), "{ranks:?}");
        assert_eq!(score("plan", "roadmap"), None);
        assert_eq!(score("  ", "anything"), None);
    }

    #[test]
    fn lines_are_found_ignoring_case() {
        let text = "intro\nThe ÉTÉ plan\nnothing\nété again";
        let hits = find_lines(text, "été", 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].line, 1);
        assert_eq!(&text[hits[0].range.clone()], "ÉTÉ");
        assert_eq!(find_lines(text, "été", 1).len(), 1);
    }

    #[test]
    fn long_lines_give_a_snippet_around_the_match() {
        let line = format!("{} needle {}", "a".repeat(300), "b".repeat(300));
        let hit = &find_lines(&line, "needle", 1)[0];
        assert!(hit.snippet.contains("needle"));
        assert!(hit.snippet.chars().count() <= SNIPPET_CHARS + 2);
    }
}
