//! The three-way merge an outside change goes through. When a note
//! changes on disk while the editor holds unsaved text, the saved text
//! both started from (`base`), the editor's (`ours`) and the disk's
//! (`theirs`) are merged by lines. Changes to different lines both land;
//! the same change made on both sides lands once; different changes to
//! the same or touching lines are a conflict, and the editor stops
//! saving and asks, as textcat does.

mod diff;

#[cfg(test)]
mod tests;

pub use diff::{diff_lines, Hunk, MAX_EDIT_DISTANCE};

use crate::edit::TextEdit;
use std::ops::Range;

/// The edits that turn `old` into `new`, whole lines at a time, sorted
/// and apart: what the editor applies to keep its caret and undo when the
/// session replaces its text.
#[must_use]
pub fn text_edits(old: &str, new: &str) -> Vec<TextEdit> {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let starts = |lines: &[&str]| {
        let mut at = 0;
        let mut out = Vec::with_capacity(lines.len() + 1);
        for line in lines {
            out.push(at);
            at += line.len();
        }
        out.push(at);
        out
    };
    let (a_at, b_at) = (starts(&a), starts(&b));
    diff_lines(&a, &b)
        .into_iter()
        .map(|hunk| {
            let range = a_at[hunk.base.start]..a_at[hunk.base.end];
            TextEdit::replace(range, &new[b_at[hunk.new.start]..b_at[hunk.new.end]])
        })
        .collect()
}

/// What a merge gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// Every change landed: the merged text
    Clean(String),
    /// Some changes touch the same lines on both sides
    Conflict(Vec<Conflict>),
}

/// Lines both sides changed differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The base's lines in question, 0-based
    pub base: Range<usize>,
    /// What the editor made of them
    pub ours: String,
    /// What the disk made of them
    pub theirs: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Ours,
    Theirs,
}

/// Merge the changes `ours` and `theirs` each made to `base`.
#[must_use]
pub fn merge3(base: &str, ours: &str, theirs: &str) -> MergeOutcome {
    if ours == theirs || theirs == base {
        return MergeOutcome::Clean(ours.to_owned());
    }
    if ours == base {
        return MergeOutcome::Clean(theirs.to_owned());
    }
    let lines = Lines {
        base: base.split_inclusive('\n').collect(),
        ours: ours.split_inclusive('\n').collect(),
        theirs: theirs.split_inclusive('\n').collect(),
    };
    let mut hunks: Vec<(Side, Hunk)> = diff_lines(&lines.base, &lines.ours)
        .into_iter()
        .map(|h| (Side::Ours, h))
        .chain(
            diff_lines(&lines.base, &lines.theirs)
                .into_iter()
                .map(|h| (Side::Theirs, h)),
        )
        .collect();
    hunks.sort_by_key(|(_, h)| (h.base.start, h.base.end));
    lines.merge(&group(hunks))
}

/// Base lines the hunks of a group cover, and the hunks.
type Group = (Range<usize>, Vec<(Side, Hunk)>);

struct Lines<'a> {
    base: Vec<&'a str>,
    ours: Vec<&'a str>,
    theirs: Vec<&'a str>,
}

/// Hunks whose base ranges overlap, or that insert at the same place or
/// at the edge of another's range (where their order is unclear),
/// gathered.
fn group(hunks: Vec<(Side, Hunk)>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (side, hunk) in hunks {
        let joins = |range: &Range<usize>| {
            hunk.base.start < range.end
                || (hunk.base.start == range.end && (hunk.base.is_empty() || range.is_empty()))
        };
        match groups.last_mut() {
            Some((range, members)) if joins(range) => {
                range.end = range.end.max(hunk.base.end);
                members.push((side, hunk));
            }
            _ => groups.push((hunk.base.clone(), vec![(side, hunk)])),
        }
    }
    groups
}

impl Lines<'_> {
    fn merge(&self, groups: &[Group]) -> MergeOutcome {
        let mut out = String::new();
        let mut conflicts = Vec::new();
        let mut at = 0;
        for (range, members) in groups {
            out.extend(self.base[at..range.start].iter().copied());
            let ours = self.region(range, members, Side::Ours);
            let theirs = self.region(range, members, Side::Theirs);
            let has = |side| members.iter().any(|(s, _)| *s == side);
            match (has(Side::Ours), has(Side::Theirs)) {
                (true, true) if ours != theirs => conflicts.push(Conflict {
                    base: range.clone(),
                    ours,
                    theirs,
                }),
                (_, false) | (true, true) => out.push_str(&ours),
                (false, true) => out.push_str(&theirs),
            }
            at = range.end;
        }
        out.extend(self.base[at..].iter().copied());
        if conflicts.is_empty() {
            MergeOutcome::Clean(out)
        } else {
            MergeOutcome::Conflict(conflicts)
        }
    }

    /// The base's lines `range` with `side`'s hunks among `members` made.
    fn region(&self, range: &Range<usize>, members: &[(Side, Hunk)], side: Side) -> String {
        let new = match side {
            Side::Ours => &self.ours,
            Side::Theirs => &self.theirs,
        };
        let mut out = String::new();
        let mut at = range.start;
        for (_, hunk) in members.iter().filter(|(s, _)| *s == side) {
            out.extend(self.base[at..hunk.base.start].iter().copied());
            out.extend(new[hunk.new.clone()].iter().copied());
            at = hunk.base.end;
        }
        out.extend(self.base[at..range.end].iter().copied());
        out
    }
}
