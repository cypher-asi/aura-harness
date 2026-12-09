//! A line-based Markdown scanner, enough for styling a note as it is
//! typed, its outline and the ranges live preview hides. It is not a
//! CommonMark parser: each line is classed on its own, but for fenced
//! code, which [`FenceTracker`] follows across lines. Setext headings,
//! HTML blocks and reference links read as paragraphs.

mod conceal;
mod inline;

#[cfg(test)]
mod tests;

pub use conceal::{concealed, Concealed, Widget};

/// What a hidden range shows, by the name the UI calls it.
pub type Shown = Widget;
pub use inline::{inline_spans, InlineSpan, InlineStyle};

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What a line of a note is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BlockKind {
    /// Nothing but whitespace
    Blank,
    /// Text
    Paragraph,
    /// `#` to `######`
    Heading {
        /// 1 to 6
        level: u8,
    },
    /// A list item: `-`, `*`, `+`, `1.` or `1)`, maybe a task
    ListItem(ListMarker),
    /// `>`
    Quote,
    /// A line opening or closing fenced code
    Fence,
    /// A line inside fenced code
    Code,
    /// `---`, `***` or `___`
    Rule,
    /// A line starting with `|`
    TableRow,
}

/// A list item's marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMarker {
    /// Bytes of indentation before it
    pub indent: usize,
    /// `-`, `*` or `+` for a bullet; `.` or `)` after an ordered number
    pub symbol: char,
    /// The number, for an ordered item
    pub number: Option<u32>,
    /// The task box: `Some(done)` for `[ ]` and `[x]`
    pub task: Option<bool>,
}

/// A line as scanned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineInfo {
    /// The 0-based line
    pub line: u32,
    /// Its bytes in the text, without the newline
    pub range: Range<usize>,
    /// What it is
    pub kind: BlockKind,
    /// The bytes of its block marker (`## `, `- [ ] `, `> `), empty when
    /// it has none
    pub marker: Range<usize>,
}

/// Every line of `text`, classed.
#[must_use]
pub fn scan(text: &str) -> Vec<LineInfo> {
    let mut fences = FenceTracker::default();
    text_lines(text)
        .map(|(line, start, body)| {
            let was_open = fences.is_open();
            let (kind, marker) = if fences.step(body) {
                let kind = if was_open && fences.is_open() {
                    BlockKind::Code
                } else {
                    BlockKind::Fence
                };
                (kind, 0..0)
            } else {
                classify(body)
            };
            LineInfo {
                line,
                range: start..start + body.len(),
                kind,
                marker: start + marker.start..start + marker.end,
            }
        })
        .collect()
}

/// What `line` is on its own (no fence state), and its marker's bytes in
/// the line.
#[must_use]
pub fn classify(line: &str) -> (BlockKind, Range<usize>) {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if trimmed.is_empty() {
        return (BlockKind::Blank, 0..0);
    }
    if let Some(level) = heading_level(trimmed) {
        let hashes = usize::from(level);
        let end = indent + hashes + usize::from(trimmed.len() > hashes);
        return (BlockKind::Heading { level }, 0..end);
    }
    if is_rule(trimmed) {
        return (BlockKind::Rule, 0..line.len());
    }
    if let Some(rest) = trimmed.strip_prefix('>') {
        let space = usize::from(rest.starts_with(' '));
        return (BlockKind::Quote, 0..indent + 1 + space);
    }
    if trimmed.starts_with('|') {
        return (BlockKind::TableRow, 0..0);
    }
    match list_marker(line, indent) {
        Some((marker, end)) => (BlockKind::ListItem(marker), 0..end),
        None => (BlockKind::Paragraph, 0..0),
    }
}

fn heading_level(trimmed: &str) -> Option<u8> {
    let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
    let after = trimmed.as_bytes().get(hashes);
    let fine = (1..=6).contains(&hashes) && after.is_none_or(|b| *b == b' ' || *b == b'\t');
    fine.then(|| u8::try_from(hashes).unwrap_or(6))
}

fn is_rule(trimmed: &str) -> bool {
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    matches!(first, '-' | '*' | '_')
        && trimmed.chars().filter(|c| *c == first).count() >= 3
        && trimmed.chars().all(|c| c == first || c == ' ')
}

/// The list marker at `indent` in `line`, and where the item's text
/// starts.
fn list_marker(line: &str, indent: usize) -> Option<(ListMarker, usize)> {
    let rest = &line[indent..];
    let (symbol, number, len) = match rest.chars().next()? {
        c @ ('-' | '*' | '+') => (c, None, 1),
        _ => {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let symbol = *rest.as_bytes().get(digits)?;
            if !(1..=9).contains(&digits) || !(symbol == b'.' || symbol == b')') {
                return None;
            }
            (char::from(symbol), rest[..digits].parse().ok(), digits + 1)
        }
    };
    let after = &rest[len..];
    if !(after.is_empty() || after.starts_with(' ')) {
        return None;
    }
    let mut end = indent + len + usize::from(!after.is_empty());
    let task = task_box(&line[end..]);
    if task.is_some() {
        end += 3 + usize::from(line.len() > end + 3);
    }
    let marker = ListMarker {
        indent,
        symbol,
        number,
        task,
    };
    Some((marker, end))
}

fn task_box(rest: &str) -> Option<bool> {
    let fine_end = |b: Option<&u8>| b.is_none_or(|b| *b == b' ');
    let bytes = rest.as_bytes();
    match bytes.get(..3)? {
        b"[ ]" if fine_end(bytes.get(3)) => Some(false),
        b"[x]" | b"[X]" if fine_end(bytes.get(3)) => Some(true),
        _ => None,
    }
}

/// Each line of `text`: its 0-based number, where it starts and its text
/// without the newline. A text ending in a newline has an empty last
/// line, as an editor shows it.
pub fn text_lines(text: &str) -> impl Iterator<Item = (u32, usize, &str)> {
    let mut start = 0;
    text.split('\n').enumerate().map(move |(n, line)| {
        let at = start;
        start += line.len() + 1;
        (u32::try_from(n).unwrap_or(u32::MAX), at, line)
    })
}

/// Follows fenced code (```` ``` ```` or `~~~`) from line to line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FenceTracker {
    open: Option<(u8, usize)>,
}

impl FenceTracker {
    /// Take the next line; whether it is code or a fence (and so has no
    /// Markdown of its own).
    pub fn step(&mut self, line: &str) -> bool {
        let fence = fence_of(line);
        match (self.open, fence) {
            (None, Some(open)) => {
                self.open = Some(open);
                true
            }
            (None, None) => false,
            (Some((symbol, count)), Some((s, c))) if s == symbol && c >= count => {
                let closes = line.trim().bytes().all(|b| b == symbol);
                if closes {
                    self.open = None;
                }
                true
            }
            (Some(_), _) => true,
        }
    }

    /// Whether a fence is open.
    #[must_use]
    pub const fn is_open(self) -> bool {
        self.open.is_some()
    }
}

fn fence_of(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let symbol = *trimmed.as_bytes().first()?;
    if symbol != b'`' && symbol != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|b| *b == symbol).count();
    (count >= 3).then_some((symbol, count))
}

/// The bytes of `line` in inline code: each `` ` `` run up to the next
/// run of the same length, backticks included.
#[must_use]
pub fn code_spans(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let run_at = |at: usize| bytes[at..].iter().take_while(|b| **b == b'`').count();
    let mut spans = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let open = run_at(at);
        let mut probe = at + open;
        let mut closed = None;
        while probe < bytes.len() {
            if bytes[probe] == b'`' {
                let run = run_at(probe);
                if run == open {
                    closed = Some(probe + run);
                    break;
                }
                probe += run;
            } else {
                probe += 1;
            }
        }
        match closed {
            Some(end) => {
                spans.push(at..end);
                at = end;
            }
            None => at += open,
        }
    }
    spans
}

/// A heading, for the outline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineEntry {
    /// 1 to 6
    pub level: u8,
    /// Its text without markers
    pub title: String,
    /// The 0-based line
    pub line: u32,
    /// Where its line starts in the text
    pub offset: usize,
}

/// The headings of `text`, in order: the OUTLINE tab.
#[must_use]
pub fn outline(text: &str) -> Vec<OutlineEntry> {
    scan(text)
        .into_iter()
        .filter_map(|info| match info.kind {
            BlockKind::Heading { level } => Some(OutlineEntry {
                level,
                title: plain_text(&text[info.marker.end..info.range.end]),
                line: info.line,
                offset: info.range.start,
            }),
            _ => None,
        })
        .collect()
}

/// `line` with its inline markers taken out, trimmed, closing `#`s too.
#[must_use]
pub fn plain_text(line: &str) -> String {
    let mut hidden: Vec<Range<usize>> = inline_spans(line, 0)
        .into_iter()
        .flat_map(|span| span.markers)
        .collect();
    hidden.sort_by_key(|range| range.start);
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    for range in hidden {
        if range.start >= at {
            out.push_str(&line[at..range.start]);
            at = range.end;
        }
    }
    out.push_str(&line[at.min(line.len())..]);
    out.trim().trim_end_matches('#').trim().to_owned()
}
