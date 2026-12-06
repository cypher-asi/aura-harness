//! How a harness notice that started a turn reads in the chat.
//!
//! A notice the harness gives an agent ([`HARNESS_LABEL`]) is written for
//! the model: machine tags such as `<queue_landed .../>` that move its
//! todos on, output excerpts in fences, and instructions on what to do
//! next. When it starts a turn, the chat shows that prompt as a message.
//! [`readable`] gives the lines the chat draws instead: one per thing the
//! notice reports, tags, fences and instructions left out.
//!
//! ## Decision: display time only
//!
//! This runs when a message is drawn. What the agent receives, what the
//! chat holds as the message's text (copied, saved, rebuilt from the
//! record) and the todo proofs read from the tags are never changed by
//! it.
//!
//! ## How a notice is read
//!
//! - A turn that folded several messages ([`HARNESS_LABEL`]-led notices
//!   and inbox messages, joined by blank lines) is read a part at a time.
//!   An inbox message reads as its folded summary ([`inbox::fold`]).
//! - A merge queue notice ([`QUEUE_CHANGES`]) reads as one line per
//!   bulleted change: entry, outcome, PR, owner, branch and short merge
//!   sha, or why it failed or parked.
//! - Any other notice reads as its first paragraph, where it says what
//!   happened; a paragraph ending in a colon brings the next line along
//!   (`Its reply:`). Later paragraphs, which tell the agent what to do,
//!   are left out.

use crate::inbox::{self, HARNESS_LABEL};

pub mod line;

#[cfg(test)]
mod line_tests;
#[cfg(test)]
mod tests;

/// The first line of the notice telling a channel's coordinator how its
/// merge queue moved; its changes follow as `- ` bullets.
pub const QUEUE_CHANGES: &str = "Merge queue changes since the last notice:";

/// What a merge queue change's line opens with in the chat.
const QUEUE_PREFIX: &str = match line::NoticeKind::MergeQueue.prefix() {
    Some(prefix) => prefix,
    None => "",
};

/// Most characters of one line, before an ellipsis.
const MAX_LINE_CHARS: usize = 240;

/// Most lines shown, before a line saying how many more there are.
const MAX_LINES: usize = 30;

/// What a notice with nothing readable left in it shows.
const BARE: &str = "Harness notice";

/// The lines the chat shows for `text`, a prompt the harness gave an
/// agent; `None` when `text` is no harness notice.
#[must_use]
pub fn readable(text: &str) -> Option<Vec<String>> {
    let body = match text.strip_prefix(HARNESS_LABEL) {
        Some(body) => body,
        // A digest of queued messages an older build wrote without the
        // label is the harness's too.
        None if crate::provenance::is_legacy_digest(text) => text,
        None => return None,
    };
    let mut lines: Vec<String> = Vec::new();
    for part in parts(body) {
        match part {
            Part::Inbox(summary) => lines.push(summary.trim().to_string()),
            Part::Harness(part) => lines.extend(notice_lines(&part)),
        }
    }
    if lines.is_empty() {
        lines.push(BARE.to_string());
    }
    Some(capped(lines))
}

/// One message of a folded turn.
#[derive(Debug)]
enum Part<'a> {
    /// The lines of a notice, past its label
    Harness(Vec<&'a str>),
    /// An inbox message's folded summary
    Inbox(&'a str),
}

/// The label's own line, as it opens each notice of a fold.
fn label_line() -> &'static str {
    HARNESS_LABEL.trim_end_matches('\n')
}

/// `body`, a notice past its label, split into the messages folded into
/// it. A part starts at a paragraph that is a notice's label or an inbox
/// message's header, never inside a fence.
fn parts(body: &str) -> Vec<Part<'_>> {
    let mut parts = vec![Part::Harness(Vec::new())];
    let mut lines = body.lines().peekable();
    let mut paragraph_start = true;
    let mut fenced = false;
    while let Some(line) = lines.next() {
        if paragraph_start && !fenced {
            if line == label_line() {
                parts.push(Part::Harness(Vec::new()));
                continue;
            }
            if let Some(summary) = lines.peek().and_then(|next| inbox_summary(line, next)) {
                lines.next();
                parts.push(Part::Inbox(summary));
                paragraph_start = false;
                continue;
            }
        }
        if is_fence(line) {
            fenced = !fenced;
        }
        paragraph_start = line.trim().is_empty();
        if let Some(Part::Harness(kept)) = parts.last_mut() {
            kept.push(line);
        }
    }
    parts
}

/// `line` when it and `next` open an inbox message: its summary line
/// followed by its naming line.
fn inbox_summary<'a>(line: &'a str, next: &str) -> Option<&'a str> {
    inbox::fold(&format!("{line}\n{next}")).map(|_| line)
}

/// What one notice's `lines` read as.
fn notice_lines(lines: &[&str]) -> Vec<String> {
    let paragraphs = paragraphs(lines);
    let Some(first) = paragraphs.first() else {
        return Vec::new();
    };
    if first.first().map(|line| line.trim()) == Some(QUEUE_CHANGES) {
        return queue_lines(first);
    }
    let mut shown: Vec<String> = first.iter().map(|line| line.trim().to_string()).collect();
    let continues = first
        .last()
        .is_some_and(|line| line.trim_end().ends_with(':'));
    if continues {
        let next = paragraphs.get(1).and_then(|next| next.first());
        shown.extend(next.map(|line| line.trim().to_string()));
    }
    shown
}

/// A merge queue notice's changes, one line each.
fn queue_lines(paragraph: &[&str]) -> Vec<String> {
    paragraph
        .iter()
        .filter_map(|line| line.trim().strip_prefix("- "))
        .map(|change| format!("{QUEUE_PREFIX}{}", change.trim()))
        .collect()
}

/// `lines` in paragraphs, without fenced blocks, machine tags or blank
/// lines.
fn paragraphs<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut paragraphs: Vec<Vec<&'a str>> = Vec::new();
    let mut current: Vec<&'a str> = Vec::new();
    let mut fenced = false;
    for line in lines {
        if is_fence(line) {
            fenced = !fenced;
            continue;
        }
        if fenced || is_tag(line) {
            continue;
        }
        if line.trim().is_empty() {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(line);
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    paragraphs
}

/// Whether `line` opens or closes a fenced block.
fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// Whether `line` is a machine tag on its own: `<queue_landed .../>`,
/// `<task_report .../>`, or a lone opening or closing tag.
fn is_tag(line: &str) -> bool {
    let line = line.trim();
    let named = line
        .strip_prefix('<')
        .map(|rest| rest.strip_prefix('/').unwrap_or(rest))
        .and_then(|rest| rest.chars().next())
        .is_some_and(|first| first.is_ascii_alphabetic());
    named && line.ends_with('>')
}

/// `lines` each cut to [`MAX_LINE_CHARS`], at most [`MAX_LINES`] of them
/// and then how many more there were.
fn capped(lines: Vec<String>) -> Vec<String> {
    let total = lines.len();
    let mut shown: Vec<String> = lines.into_iter().take(MAX_LINES).map(cut).collect();
    if total > MAX_LINES {
        shown.push(format!("… and {} more", total - MAX_LINES));
    }
    shown
}

/// `line` cut to [`MAX_LINE_CHARS`] characters, an ellipsis ending one
/// that was longer.
fn cut(line: String) -> String {
    if line.chars().count() <= MAX_LINE_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(MAX_LINE_CHARS - 1).collect();
    cut.push('…');
    cut
}
