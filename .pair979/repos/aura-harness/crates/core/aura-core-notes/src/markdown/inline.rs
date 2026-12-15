//! Inline Markdown in one line: emphasis, code, underline, links, tags.

use super::code_spans;
use crate::mentions::{mentions, Sigil};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// How an inline span is styled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InlineStyle {
    /// `**x**` or `__x__`
    Bold,
    /// `*x*` or `_x_`
    Italic,
    /// `~~x~~`
    Strike,
    /// `` `x` ``
    Code,
    /// `<u>x</u>`, textcat's underline
    Underline,
    /// `[text](url)`
    Link,
    /// `[[file]]`
    WikiLink,
    /// `#topic`
    Tag,
    /// `@name`
    Mention,
}

/// A styled run of a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineSpan {
    /// Its style
    pub style: InlineStyle,
    /// Its bytes, markers included
    pub range: Range<usize>,
    /// Its markers' bytes, which live preview hides
    pub markers: Vec<Range<usize>>,
}

/// The inline spans of `line`, whose first byte is at `start` in the
/// text; sorted by where they start.
#[must_use]
pub fn inline_spans(line: &str, start: usize) -> Vec<InlineSpan> {
    let mut taken = vec![false; line.len()];
    let mut spans = Vec::new();
    for range in code_spans(line) {
        let ticks = line[range.clone()]
            .bytes()
            .take_while(|b| *b == b'`')
            .count();
        mark(&mut taken, range.clone());
        spans.push(InlineSpan {
            style: InlineStyle::Code,
            markers: vec![
                range.start..range.start + ticks,
                range.end - ticks..range.end,
            ],
            range,
        });
    }
    for mention in mentions(line) {
        if taken[mention.range.start] {
            continue;
        }
        mark(&mut taken, mention.range.clone());
        spans.push(mention_span(mention.sigil, mention.range));
    }
    links(line, &mut taken, &mut spans);
    for (open, close, style) in PAIRS {
        pairs(line, open, close, *style, &mut taken, &mut spans);
    }
    for span in &mut spans {
        shift(&mut span.range, start);
        span.markers.iter_mut().for_each(|m| shift(m, start));
    }
    spans.sort_by_key(|span| (span.range.start, std::cmp::Reverse(span.range.end)));
    spans
}

const PAIRS: &[(&str, &str, InlineStyle)] = &[
    ("<u>", "</u>", InlineStyle::Underline),
    ("**", "**", InlineStyle::Bold),
    ("__", "__", InlineStyle::Bold),
    ("~~", "~~", InlineStyle::Strike),
    ("*", "*", InlineStyle::Italic),
    ("_", "_", InlineStyle::Italic),
];

fn mention_span(sigil: Sigil, range: Range<usize>) -> InlineSpan {
    let (style, markers) = match sigil {
        Sigil::Link => (
            InlineStyle::WikiLink,
            vec![range.start..range.start + 2, range.end - 2..range.end],
        ),
        Sigil::Hash => (InlineStyle::Tag, Vec::new()),
        Sigil::At => (InlineStyle::Mention, Vec::new()),
    };
    InlineSpan {
        style,
        range,
        markers,
    }
}

/// `[text](url)`: the text shows, the brackets and the url hide.
fn links(line: &str, taken: &mut [bool], spans: &mut Vec<InlineSpan>) {
    let mut from = 0;
    while let Some(open) = line[from..].find('[').map(|at| at + from) {
        from = open + 1;
        if taken[open] {
            continue;
        }
        let Some(close) = line[open..].find("](").map(|at| at + open) else {
            continue;
        };
        let Some(end) = line[close..].find(')').map(|at| at + close + 1) else {
            continue;
        };
        if close == open + 1 || (open..end).any(|at| taken[at]) {
            continue;
        }
        mark(taken, open..end);
        spans.push(InlineSpan {
            style: InlineStyle::Link,
            range: open..end,
            markers: vec![open..open + 1, close..end],
        });
        from = end;
    }
}

/// Spans opened by `open` and closed by the next free `close` on the
/// line, around text that neither starts nor ends with a space.
fn pairs(
    line: &str,
    open: &str,
    close: &str,
    style: InlineStyle,
    taken: &mut [bool],
    spans: &mut Vec<InlineSpan>,
) {
    let mut from = 0;
    while let Some(start) = find_free(line, open, from, taken) {
        from = start + open.len();
        if !opens(line, start, open) {
            continue;
        }
        let inner = start + open.len();
        let Some(end) = find_free(line, close, inner, taken) else {
            return;
        };
        if end == inner || !closes(line, end, close) {
            continue;
        }
        let range = start..end + close.len();
        mark(taken, start..inner);
        mark(taken, end..range.end);
        spans.push(InlineSpan {
            style,
            markers: vec![start..inner, end..range.end],
            range: range.clone(),
        });
        from = range.end;
    }
}

fn find_free(line: &str, needle: &str, from: usize, taken: &[bool]) -> Option<usize> {
    let mut at = from;
    while let Some(found) = line.get(at..)?.find(needle).map(|i| i + at) {
        if (found..found + needle.len()).all(|i| !taken[i]) {
            return Some(found);
        }
        at = found + 1;
    }
    None
}

fn opens(line: &str, at: usize, open: &str) -> bool {
    let next = line[at + open.len()..].chars().next();
    let prev = line[..at].chars().next_back();
    let not_space = next.is_some_and(|c| !c.is_whitespace());
    let word_ok = !open.starts_with('_') || prev.is_none_or(|c| !c.is_alphanumeric());
    let not_doubled = open.len() > 1 || !is_same(next, open) && !is_same(prev, open);
    not_space && word_ok && not_doubled
}

fn closes(line: &str, at: usize, close: &str) -> bool {
    let prev = line[..at].chars().next_back();
    let next = line[at + close.len()..].chars().next();
    let not_space = prev.is_some_and(|c| !c.is_whitespace());
    let word_ok = !close.starts_with('_') || next.is_none_or(|c| !c.is_alphanumeric());
    let not_doubled = close.len() > 1 || !is_same(next, close) && !is_same(prev, close);
    not_space && word_ok && not_doubled
}

fn is_same(c: Option<char>, marker: &str) -> bool {
    c.is_some_and(|c| marker.starts_with(c))
}

fn mark(taken: &mut [bool], range: Range<usize>) {
    for slot in &mut taken[range] {
        *slot = true;
    }
}

fn shift(range: &mut Range<usize>, by: usize) {
    range.start += by;
    range.end += by;
}
