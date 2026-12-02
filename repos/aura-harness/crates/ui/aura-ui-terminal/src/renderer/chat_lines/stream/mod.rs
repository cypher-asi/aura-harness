//! A reply laid out as it streams.
//!
//! Laying the whole reply out again for every chunk makes a frame cost
//! more the longer the reply gets. A reply is laid out a line at a time,
//! though, and little in it reaches across a blank line, and nothing into
//! or out of a code block. Fields do: the blank lines between two list
//! items that start with a label are not drawn, and where a record starts
//! depends on the fields above. So what comes before the last break that
//! no field reaches across is laid out once and kept, and only the rest,
//! the paragraph, list or table still being written, is laid out again. A
//! code block still being written keeps the rows of its lines too
//! ([`code`]).

mod code;

use super::super::markdown::{may_continue_list, may_join_list};
use super::noting_plain;
use crate::app::{CodeCopyHit, LinkHit};
use crate::components::{Message, MessageRole};
use crate::Theme;
use code::{fence_line, is_fence, OpenCode};
use ratatui::text::Line;

/// The part of a streaming reply that is laid out for good.
#[derive(Debug, Default)]
pub(super) struct Settled {
    /// The reply's text up to the break the rest starts after, or to the
    /// lines taken of the code block it ends in
    text: String,
    /// How many of the block's lines that text is drawn as
    lines: usize,
    /// The code block the text ends in
    open: Option<OpenCode>,
    /// How much highlighting was done later before code went plain into
    /// the lines laid out for good (see `BlockLines::plain`)
    plain: Option<u64>,
    /// Code blocks closed in the reply so far, for frame notes
    closed: usize,
}

/// Lines, whether each is prose (see `BlockLines::prose`), and the copy
/// buttons and links among them, `line` counted in the lines.
#[derive(Debug, Default)]
pub(super) struct Laid {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) prose: Vec<Option<u16>>,
    pub(super) codes: Vec<CodeCopyHit>,
    pub(super) links: Vec<LinkHit>,
}

impl Laid {
    /// Lines with no prose, copy buttons or links.
    pub(super) fn of(lines: Vec<Line<'static>>) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }

    /// Put `more` lines after these, whose last may have no entry in
    /// `prose`, with their copy buttons and links moved down to match and
    /// the links numbered after these.
    pub(super) fn add(&mut self, more: Self) {
        self.prose.resize(self.lines.len(), None);
        self.prose.extend(more.prose);
        let start = self.lines.len();
        self.codes
            .extend(more.codes.into_iter().map(|hit| CodeCopyHit {
                line: start + hit.line,
                ..hit
            }));
        let shift = (start, 0, LinkHit::numbers(&self.links));
        self.links
            .extend(more.links.into_iter().map(|hit| hit.moved(shift)));
        self.lines.extend(more.lines);
    }

    /// Move what is on the lines `rows` further down, as rows are put
    /// before them.
    pub(super) fn push_down(&mut self, rows: usize) {
        for hit in &mut self.codes {
            hit.line += rows;
        }
        for hit in &mut self.links {
            hit.line += rows;
        }
        if !self.prose.is_empty() {
            self.prose.splice(0..0, std::iter::repeat_n(None, rows));
        }
    }

    /// Take the first `rows` lines off, moving what is on the rest up to
    /// match: undoes [`Self::push_down`] and the rows put in.
    pub(super) fn pull_up(&mut self, rows: usize) {
        let rows = rows.min(self.lines.len());
        self.lines.drain(..rows);
        self.prose.drain(..rows.min(self.prose.len()));
        self.codes.retain(|hit| hit.line >= rows);
        for hit in &mut self.codes {
            hit.line -= rows;
        }
        self.links.retain(|hit| hit.line >= rows);
        for hit in &mut self.links {
            hit.line -= rows;
        }
    }

    /// Keep only the first `lines` lines and what is on them.
    fn truncate(&mut self, lines: usize) {
        self.lines.truncate(lines);
        self.prose.truncate(lines);
        self.codes.retain(|hit| hit.line < lines);
        self.links.retain(|hit| hit.line < lines);
    }
}

/// Whether `message` is a reply still being written, which is laid out a
/// part at a time.
pub(super) fn applies(message: &Message) -> bool {
    message.is_streaming() && is_reply(message)
}

/// Whether `message` is the agent's reply, which is laid out a part at a
/// time while it is written, and finished from there once it is.
pub(super) fn is_reply(message: &Message) -> bool {
    message.role() == MessageRole::Assistant
        && message.activity_step().is_none()
        && message.shell_run().is_none()
        && message.diff_block().is_none()
}

impl Settled {
    /// Lay `content` out as `render` would in one go, calling it only for
    /// what was not settled before; a code block still being written is
    /// drawn `width` columns wide in `theme`, as `render` draws it, its
    /// copy button's icon the front end's own when `hosted`. `laid`
    /// is the block's as the last call left it, with whatever was put
    /// after it since.
    pub(super) fn extend(
        &mut self,
        content: &str,
        laid: &mut Laid,
        render: impl Fn(&str) -> Laid,
        look: ((usize, bool), &Theme),
    ) {
        if !content.starts_with(self.text.as_str()) {
            // The reply was replaced, not added to
            *self = Self::default();
        }
        laid.truncate(self.lines);
        loop {
            let rest = &content[self.text.len()..];
            if let Some(open) = &mut self.open {
                let (taken, closed) = open.take(rest, look.1);
                let after = &rest[taken..closed.unwrap_or(rest.len())];
                // Rows of an open block drawn plain are not kept; a
                // closed block's all are.
                let mut plain = None;
                let kept = noting_plain(&mut plain, || open.draw(laid, after, look));
                let Some(end) = closed else {
                    self.text.push_str(&rest[..taken]);
                    self.lines = kept;
                    return;
                };
                self.plain = self.plain.or(plain);
                self.text.push_str(&rest[..end]);
                self.open = None;
                self.closed += 1;
                self.lines = laid.lines.len();
                continue;
            }
            let rest = self.settle(rest, laid, &render);
            let Some((fence, whole)) = fence_line(rest) else {
                laid.add(render(rest));
                return;
            };
            self.open = Some(OpenCode::open(fence, laid));
            self.text.push_str(whole);
        }
    }

    /// Lay out what `rest`, the reply past `text`, has before its last
    /// break and keep it. Returns what comes after.
    fn settle<'a>(
        &mut self,
        rest: &'a str,
        laid: &mut Laid,
        render: impl Fn(&str) -> Laid,
    ) -> &'a str {
        let Some(found) = last_break(rest) else {
            return rest;
        };
        let before = noting_plain(&mut self.plain, || render(&rest[..found.before]));
        laid.add(before);
        laid.add(Laid {
            lines: vec![Line::default(); found.blank],
            prose: vec![Some(0); found.blank],
            ..Laid::default()
        });
        self.lines = laid.lines.len();
        self.text.push_str(&rest[..found.after]);
        &rest[found.after..]
    }

    /// How much highlighting was done later before code went plain into
    /// what is laid out for good, which is then laid out afresh once that
    /// moves.
    pub(super) const fn plain(&self) -> Option<u64> {
        self.plain
    }

    /// Code blocks closed in the reply so far.
    pub(super) const fn closed(&self) -> usize {
        self.closed
    }

    /// Lines highlighted in the code block the reply ends in.
    #[cfg(test)]
    fn highlighted(&self) -> Option<usize> {
        self.open.as_ref().map(OpenCode::highlighted)
    }
}

/// A place a reply can be cut in two that are laid out apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Break {
    /// Where the first part ends, after its last line's newline
    before: usize,
    /// Blank lines drawn between the parts
    blank: usize,
    /// Where the second part starts, at a line of text
    after: usize,
}

/// A line of text the text before a break can end with.
#[derive(Debug, Clone, Copy)]
struct Ending {
    /// Where the line ends, after its newline
    at: usize,
    /// Whether the line may be part of a list, which a gap after it may
    /// not end before a field
    list: bool,
    /// Empty lines after it so far
    blank: usize,
}

/// The last break in `text`, if it has one. `text` starts at a line
/// outside any code block. A code block is laid out apart from the text
/// around it, so a break goes before a whole line that opens one and
/// after a whole line that closes one. In text, a break goes before a
/// whole line that follows empty lines, unless the line before may be in
/// a list that the line after may join.
///
/// The line has to be whole because until then it may yet turn out to
/// open or close a code block. Text has to be parted from text by an
/// empty line because a table's rows, the gap before a heading and the
/// gap between two lines of text depend on the line before them. Fields
/// depend on the list items above them, across empty lines.
fn last_break(text: &str) -> Option<Break> {
    let mut found = None;
    let mut ending: Option<Ending> = None;
    let mut in_code = false;
    let mut at = 0;
    for whole in text.split_inclusive('\n') {
        let Some(line) = whole.strip_suffix('\n') else {
            break;
        };
        let line = line.strip_suffix('\r').unwrap_or(line);
        let start = at;
        at += whole.len();
        if is_fence(line) {
            let cut = if in_code { at } else { start };
            if cut > 0 {
                found = Some(Break {
                    before: cut,
                    blank: 0,
                    after: cut,
                });
            }
            in_code = !in_code;
            ending = None;
            continue;
        }
        if in_code {
            continue;
        }
        if line.is_empty() {
            if let Some(ending) = &mut ending {
                ending.blank += 1;
            }
            continue;
        }
        let joins = may_join_list(line);
        if let Some(last) = ending.filter(|last| last.blank > 0 && !(last.list && joins)) {
            found = Some(Break {
                before: last.at,
                blank: last.blank,
                after: start,
            });
        }
        ending = Some(Ending {
            at,
            list: may_continue_list(line),
            blank: 0,
        });
    }
    found
}

#[cfg(test)]
mod tests;
