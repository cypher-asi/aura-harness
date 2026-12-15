//! The scanner: one pass over each line, skipping code.

use super::{Directive, Mention, Sigil};
use crate::entities::{canonical_label, canonical_link};
use crate::markdown::{code_spans, text_lines, FenceTracker};
use std::ops::Range;

/// Every tag, mention and link in `text`, in order.
#[must_use]
pub fn mentions(text: &str) -> Vec<Mention> {
    let mut out = Vec::new();
    let mut fences = FenceTracker::default();
    for (line_no, start, line) in text_lines(text) {
        if fences.step(line) {
            continue;
        }
        scan_line(line, start, line_no, &mut out);
    }
    out
}

/// Every directive in `text`: lines opening with `@name:`.
#[must_use]
pub fn directives(text: &str) -> Vec<Directive> {
    let mut out = Vec::new();
    let mut fences = FenceTracker::default();
    for (line_no, start, line) in text_lines(text) {
        if fences.step(line) {
            continue;
        }
        if let Some(directive) = directive_of(line, start, line_no) {
            out.push(directive);
        }
    }
    out
}

fn directive_of(line: &str, start: usize, line_no: u32) -> Option<Directive> {
    let body = line.trim_start();
    let rest = body.strip_prefix('@')?;
    let (label, after) = match rest.strip_prefix('[') {
        Some(inner) => {
            let close = inner.find(']')?;
            (inner[..close].trim(), &inner[close + 1..])
        }
        None => {
            let end = rest.find(':')?;
            (&rest[..end], &rest[end..])
        }
    };
    let text = after.strip_prefix(':')?;
    let fine = !label.is_empty()
        && (body.as_bytes().get(1) == Some(&b'[') || label.chars().all(is_at_char));
    fine.then(|| Directive {
        target: label.to_owned(),
        canonical: canonical_label(label),
        text: text.trim().to_owned(),
        line: line_no,
        range: start..start + line.len(),
    })
}

fn scan_line(line: &str, start: usize, line_no: u32, out: &mut Vec<Mention>) {
    let code = code_spans(line);
    let mut prev: Option<char> = None;
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if let Some(span) = code.iter().find(|span| span.contains(&at)) {
            let end = span.end;
            while chars.peek().is_some_and(|(i, _)| *i < end) {
                chars.next();
            }
            prev = Some('`');
            continue;
        }
        let found = match c {
            '[' if line[at..].starts_with("[[") => link_at(line, at),
            '#' if at_boundary(prev) => tag_at(line, at, Sigil::Hash),
            '@' if at_boundary(prev) => tag_at(line, at, Sigil::At),
            _ => None,
        };
        match found {
            Some((range, label, sigil)) => {
                let end = range.end;
                out.push(mention(sigil, label, range, start, line_no));
                while chars.peek().is_some_and(|(i, _)| *i < end) {
                    chars.next();
                }
                prev = line[..end].chars().next_back();
            }
            None => prev = Some(c),
        }
    }
}

fn mention(sigil: Sigil, label: &str, range: Range<usize>, start: usize, line: u32) -> Mention {
    let canonical = match sigil {
        Sigil::Link => canonical_link(label),
        Sigil::Hash | Sigil::At => canonical_label(label),
    };
    Mention {
        sigil,
        label: label.to_owned(),
        canonical,
        range: start + range.start..start + range.end,
        line,
    }
}

type Found<'a> = (Range<usize>, &'a str, Sigil);

fn link_at(line: &str, at: usize) -> Option<Found<'_>> {
    let inner_start = at + 2;
    let close = line[inner_start..].find("]]")? + inner_start;
    let inner = &line[inner_start..close];
    if inner.contains('[') || inner.contains(']') {
        return None;
    }
    let target = inner.split('|').next().unwrap_or(inner).trim();
    (!target.is_empty()).then_some((at..close + 2, target, Sigil::Link))
}

fn tag_at(line: &str, at: usize, sigil: Sigil) -> Option<Found<'_>> {
    let body = at + 1;
    if line[body..].starts_with('[') {
        let close = line[body + 1..].find(']')? + body + 1;
        let inner = line[body + 1..close].trim();
        let fine = !inner.is_empty() && !inner.contains('[');
        return fine.then_some((at..close + 1, inner, sigil));
    }
    let is_label = match sigil {
        Sigil::Hash => is_hash_char,
        _ => is_at_char,
    };
    let len: usize = line[body..]
        .chars()
        .take_while(|c| is_label(*c))
        .map(char::len_utf8)
        .sum();
    let label = line[body..body + len].trim_end_matches(['.', '-', '/']);
    let first = label.chars().next()?;
    let first_ok = match sigil {
        Sigil::Hash => first.is_alphabetic(),
        _ => first.is_alphanumeric(),
    };
    first_ok.then_some((at..body + label.len(), label, sigil))
}

/// Whether a `#` or `@` after `prev` starts a mention: at the start, or
/// after a character that can't be in a word, a link's path or an entity.
fn at_boundary(prev: Option<char>) -> bool {
    prev.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '&' | '#' | '@' | '/' | '`')))
}

fn is_hash_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn is_at_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.')
}
