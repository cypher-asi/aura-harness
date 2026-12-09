//! The text area's text: the string and where each line starts, kept
//! current as edits land, and the moves a caret makes through it.

use super::Edit;
use std::ops::Range;

/// The text and its line starts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Buffer {
    text: String,
    /// Byte offset of each line's first byte; always holds 0
    starts: Vec<usize>,
}

impl Buffer {
    pub(super) fn new(text: String) -> Self {
        let starts = line_starts(&text);
        Self { text, starts }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn len(&self) -> usize {
        self.text.len()
    }

    /// How many lines: one more than its newlines.
    pub(super) fn lines(&self) -> usize {
        self.starts.len()
    }

    /// Line `line`'s bytes, without its newline.
    pub(super) fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.starts.get(line).copied().unwrap_or(self.text.len());
        let end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |next| next - 1);
        start..end.max(start)
    }

    /// Whether `edits` can apply: in bounds, on char boundaries, sorted
    /// and apart.
    pub(super) fn valid(&self, edits: &[Edit]) -> bool {
        let mut at = 0;
        edits.iter().all(|edit| {
            let Range { start, end } = edit.range;
            let fine = start >= at
                && start <= end
                && end <= self.text.len()
                && self.text.is_char_boundary(start)
                && self.text.is_char_boundary(end);
            at = end;
            fine
        })
    }

    /// Apply `edits`, checked with [`Self::valid`] first; returns the
    /// edits that undo them.
    pub(super) fn apply(&mut self, edits: &[Edit]) -> Vec<Edit> {
        let mut out = String::with_capacity(self.text.len());
        let mut inverse = Vec::with_capacity(edits.len());
        let mut at = 0;
        for edit in edits {
            out.push_str(&self.text[at..edit.range.start]);
            let start = out.len();
            out.push_str(&edit.insert);
            inverse.push(Edit {
                range: start..out.len(),
                insert: self.text[edit.range.clone()].to_owned(),
            });
            at = edit.range.end;
        }
        out.push_str(&self.text[at..]);
        *self = Self::new(out);
        inverse
    }

    /// The char boundary before `at`.
    pub(super) fn prev(&self, at: usize) -> usize {
        self.text[..at.min(self.len())]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    /// The char boundary after `at`.
    pub(super) fn next(&self, at: usize) -> usize {
        let at = at.min(self.len());
        self.text[at..]
            .chars()
            .next()
            .map_or(at, |c| at + c.len_utf8())
    }

    /// The start of the word before `at`, past any space before it.
    pub(super) fn word_back(&self, at: usize) -> usize {
        let before = &self.text[..at.min(self.len())];
        let mut chars = before.char_indices().rev().peekable();
        while chars.next_if(|(_, c)| !is_word(*c)).is_some() {}
        let mut start = chars.peek().map_or(0, |(i, _)| *i);
        for (i, c) in chars {
            if !is_word(c) {
                break;
            }
            start = i;
        }
        start
    }

    /// The end of the word after `at`, past any space before it.
    pub(super) fn word_on(&self, at: usize) -> usize {
        let at = at.min(self.len());
        let mut end = at;
        let mut seen_word = false;
        for (i, c) in self.text[at..].char_indices() {
            if is_word(c) {
                seen_word = true;
            } else if seen_word {
                break;
            }
            end = at + i + c.len_utf8();
        }
        end
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_edits() {
        let mut buffer = Buffer::new("ab\ncd".into());
        assert_eq!((buffer.lines(), buffer.line_range(1)), (2, 3..5));
        let undo = buffer.apply(&[Edit {
            range: 1..1,
            insert: "\nx".into(),
        }]);
        assert_eq!(buffer.text(), "a\nxb\ncd");
        assert_eq!(buffer.lines(), 3);
        buffer.apply(&undo);
        assert_eq!(buffer.text(), "ab\ncd");
    }

    #[test]
    fn moves_step_whole_chars_and_words() {
        let buffer = Buffer::new("é  word, next".into());
        assert_eq!(buffer.next(0), 2);
        assert_eq!(buffer.prev(2), 0);
        assert_eq!(buffer.word_on(2), 8);
        assert_eq!(buffer.word_back(8), 4);
        assert_eq!(buffer.word_back(4), 0);
    }

    #[test]
    fn bad_edits_are_not_valid() {
        let buffer = Buffer::new("é".into());
        let edit = |range| Edit {
            range,
            insert: String::new(),
        };
        assert!(buffer.valid(&[edit(0..2)]));
        assert!(!buffer.valid(&[edit(0..1)]));
        assert!(!buffer.valid(&[edit(0..3)]));
        assert!(!buffer.valid(&[edit(1..2), edit(0..0)]));
    }
}
