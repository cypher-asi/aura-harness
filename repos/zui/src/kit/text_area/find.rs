//! Finding text: every match of a query, ignoring case, and which one
//! is current.

use std::ops::Range;

/// The matches of the last query.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Find {
    pub(super) query: String,
    pub(super) matches: Vec<Range<usize>>,
    pub(super) current: Option<usize>,
}

impl Find {
    /// Find `query` in `text`.
    pub(super) fn search(text: &str, query: &str) -> Self {
        let matches = if query.is_empty() {
            Vec::new()
        } else {
            matches(text, query)
        };
        Self {
            query: query.to_owned(),
            matches,
            current: None,
        }
    }

    /// The match after (`forward`) or before byte `from`, wrapping;
    /// made current.
    pub(super) fn step(&mut self, from: usize, forward: bool) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            return None;
        }
        let index = if forward {
            self.matches
                .iter()
                .position(|m| m.start >= from)
                .unwrap_or(0)
        } else {
            self.matches
                .iter()
                .rposition(|m| m.end < from)
                .unwrap_or(self.matches.len() - 1)
        };
        self.current = Some(index);
        self.matches.get(index).cloned()
    }
}

/// Every match of `query` in `text`, ignoring case, apart.
fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let wanted: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut found = Vec::new();
    let mut after = 0;
    for (start, _) in text.char_indices() {
        if start < after {
            continue;
        }
        if let Some(end) = match_at(text, start, &wanted) {
            found.push(start..end);
            after = end;
        }
    }
    found
}

fn match_at(text: &str, start: usize, wanted: &[char]) -> Option<usize> {
    let mut lowered = text[start..]
        .char_indices()
        .flat_map(|(i, c)| c.to_lowercase().map(move |l| (i + c.len_utf8(), l)));
    let mut end = start;
    for want in wanted {
        let (next, got) = lowered.next()?;
        if got != *want {
            return None;
        }
        end = start + next;
    }
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_ignore_case_and_step_round() {
        let mut find = Find::search("Été plan, PLAN, été", "été");
        assert_eq!(find.matches.len(), 2);
        assert_eq!(find.step(1, true), Some(18..23));
        assert_eq!(find.step(25, true), Some(0..5));
        assert_eq!(find.step(0, false), Some(18..23));
        assert!(Find::search("x", "").matches.is_empty());
    }
}
