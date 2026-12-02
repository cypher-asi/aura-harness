//! A message's text as the chat's elements: fenced code set apart from
//! the markdown around it, read line by line as
//! [`parse_content_segments`](crate::renderer::markdown::parse_content_segments)
//! reads it.
//!
//! A reply being written is settled a part at a time. The text up to the
//! last blank line that nothing after it can change is built once and
//! kept; each new chunk builds only what comes after. Building in parts
//! gives the same elements as building the whole, because a part ends
//! only where the markdown reader starts afresh: on a blank line outside
//! code, after a line that is neither a fence nor a line a list could go
//! on from.

use crate::renderer::markdown::{may_continue_list, Breaks, DocText};
use crate::Theme;
use ratatui::style::Style;

/// How a message's text is read.
#[derive(Clone, Copy)]
pub(super) struct TextStyle<'a> {
    pub(super) base: Style,
    pub(super) theme: &'a Theme,
    pub(super) breaks: Breaks,
}

/// Build `lines`, a message's text or a part of it, into `out`.
/// `continues` when they go on from text before them in the same
/// stretch of markdown, whose blank lines are then not leading ones.
pub(super) fn build(out: &mut DocText, lines: &[&str], style: TextStyle<'_>, continues: bool) {
    let mut text: Vec<&str> = Vec::new();
    let mut code: Option<(String, Vec<&str>)> = None;
    // Blank lines a stretch of text starts with are dropped, as the
    // terminal drops them.
    let mut leading = !continues;
    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            match code.take() {
                Some((language, body)) => {
                    out.code(&language, &body, style.theme);
                    leading = true;
                }
                None => {
                    flush(out, &mut text, style);
                    code = Some((trimmed.trim_start_matches('`').to_string(), Vec::new()));
                }
            }
        } else if let Some((_, body)) = &mut code {
            body.push(line);
        } else if !(leading && line.is_empty()) {
            leading = false;
            text.push(line);
        }
    }
    match code {
        // A fence left open runs to the end, so code still streaming in
        // is drawn as code.
        Some((language, body)) => out.code(&language, &body, style.theme),
        None => flush(out, &mut text, style),
    }
}

/// Build the stretch of markdown `text` holds, emptying it. Its last
/// line is dropped when blank, as joining the lines and splitting them
/// again drops it.
fn flush(out: &mut DocText, text: &mut Vec<&str>, style: TextStyle<'_>) {
    if text.last().is_some_and(|line| line.is_empty()) {
        text.pop();
    }
    if !text.is_empty() {
        out.markdown(text, (style.base, style.theme), style.breaks);
    }
    text.clear();
}

/// The lines of `content`, as `str::lines` splits them, each with the
/// byte it starts at.
pub(super) fn lines_of(content: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut at = 0;
    for piece in content.split_inclusive('\n') {
        let line = piece.strip_suffix('\n').unwrap_or(piece);
        let line = line.strip_suffix('\r').unwrap_or(line);
        lines.push((at, line));
        at += piece.len();
    }
    lines
}

/// The last line of `lines` the text can be settled before: a blank
/// line, complete, after a line of text outside code that no list goes
/// on from. Everything before it reads the same whatever comes after.
pub(super) fn settle_point(lines: &[(usize, &str)]) -> Option<usize> {
    let mut fences = 0_usize;
    let mut point = None;
    for (index, (_, line)) in lines.iter().enumerate() {
        let complete = index + 1 < lines.len();
        if complete && index > 0 && line.is_empty() && fences.is_multiple_of(2) {
            let before = lines[index - 1].1;
            let fence = before.trim().starts_with("```");
            if !before.is_empty() && !fence && !may_continue_list(before) {
                point = Some(index);
            }
        }
        if line.trim().starts_with("```") {
            fences += 1;
        }
    }
    point
}

/// A reply being written, as far as it is settled.
#[derive(Debug, Clone, Default)]
pub(super) struct Settled {
    /// The text settled, which the reply still starts with
    prefix: String,
    /// Its lines
    lines: usize,
    /// What it was built into
    text: DocText,
}

impl Settled {
    /// The elements of `content`, a reply being written: settled as far
    /// as it can be, building only what is new since `self` was.
    pub(super) fn extend(&mut self, content: &str, style: TextStyle<'_>) -> DocText {
        if !content.starts_with(&self.prefix) {
            *self = Self::default();
        }
        let lines = lines_of(content);
        let plain: Vec<&str> = lines.iter().map(|(_, line)| *line).collect();
        if let Some(point) = settle_point(&lines).filter(|point| *point > self.lines) {
            let continues = self.lines > 0;
            build(&mut self.text, &plain[self.lines..point], style, continues);
            self.lines = point;
            self.prefix = content[..lines[point].0].to_string();
        }
        let mut out = self.text.clone();
        build(&mut out, &plain[self.lines..], style, self.lines > 0);
        out
    }
}
