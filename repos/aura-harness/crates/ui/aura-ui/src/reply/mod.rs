//! How a message the user sends in reply to another reads, to the agent
//! and in the chat. The user picks Reply in a chat message's right-click
//! menu; the next message they send starts with a quote of it.
//!
//! The reply travels inside the message's text, as a markdown block
//! quote at its very start, then a blank line and what the user typed:
//!
//! ```text
//! > Replying to RUS561 (2026-12-06 14:03 UTC):
//! > The merge queue is green; shipping the fix now.
//! >
//! > Second paragraph of what they wrote…
//!
//! What the user typed.
//! ```
//!
//! - The head line is `> Replying to <author> (<time>):`, the time in UTC
//!   as `YYYY-MM-DD HH:MM UTC`, or `> Replying to <author>:` when the
//!   time is not known. The author is a chat's sender label: an agent's
//!   code, the coordinator's name, the user's name or `You`.
//! - Each line of the quote follows as `> <line>`; a blank line is a bare
//!   `>`. A line that was itself quoted keeps its own `>`.
//! - The quote is cut to [`MOST_LINES`] lines and [`MOST_CHARS`]
//!   characters, at a word where it can, the cut marked with `…`; a code
//!   fence the cut leaves open is closed. A reply to a reply quotes only
//!   the words of the message replied to, never its quote, so quotes
//!   never nest.
//!
//! Carrying it in the text means every path keeps it with no field of
//! its own: the agent's prompt, a busy agent's queue, a channel post, the
//! prompt a channel member is handed and the saved history. A model
//! reads it as the quote it looks like. Only the exact head at the very
//! start of a message is read back ([`split`]); `@mentions` are read from
//! [`body`] alone, so a mention in the quote never routes the message.

#[cfg(test)]
mod tests;

/// What a reply's head line starts with.
pub const HEAD: &str = "> Replying to ";

/// Most lines of the message a reply quotes.
pub const MOST_LINES: usize = 12;

/// Most characters of the message a reply quotes.
pub const MOST_CHARS: usize = 600;

/// What marks a quote cut short.
const CUT: char = '…';

/// The message a reply answers: who wrote it, when, and the part of it
/// quoted.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplyTo {
    /// Its sender, as the chat's header names them
    pub author: String,
    /// When it was sent, as `YYYY-MM-DD HH:MM UTC`
    pub at: Option<String>,
    /// Its text, cut to [`MOST_LINES`] and [`MOST_CHARS`]
    pub quote: String,
}

impl ReplyTo {
    /// A reply to `text` by `author`, sent `at`: the quote is `text`'s
    /// own words, past any reply head it has, cut short.
    #[must_use]
    pub fn new(author: &str, at: Option<String>, text: &str) -> Self {
        Self {
            author: one_line(author),
            at: at.map(|at| one_line(&at)),
            quote: cut(body(text)),
        }
    }

    /// `body` with the reply's head before it: the text sent.
    #[must_use]
    pub fn wrap(&self, body: &str) -> String {
        let mut out = String::with_capacity(self.quote.len() + body.len() + 64);
        out.push_str(HEAD);
        out.push_str(&self.author);
        if let Some(at) = &self.at {
            out.push_str(" (");
            out.push_str(at);
            out.push(')');
        }
        out.push_str(":\n");
        for line in self.quote.lines() {
            if line.trim().is_empty() {
                out.push_str(">\n");
            } else {
                out.push_str("> ");
                out.push_str(line);
                out.push('\n');
            }
        }
        out.push('\n');
        out.push_str(body);
        out
    }

    /// The quote's first line with words on it, for a one-line excerpt.
    #[must_use]
    pub fn excerpt(&self) -> &str {
        first_words(self.quote.lines())
    }
}

/// A message's text read as a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replied<'a> {
    /// Who wrote the message it answers
    pub author: &'a str,
    /// When that was sent
    pub at: Option<&'a str>,
    /// The lines quoted, without their `>`
    pub quote: Vec<&'a str>,
    /// What the user wrote
    pub body: &'a str,
}

impl Replied<'_> {
    /// The quote's first line with words on it.
    #[must_use]
    pub fn excerpt(&self) -> &str {
        first_words(self.quote.iter().copied())
    }
}

/// `text` read as a reply: `None` unless it starts with a reply's head,
/// exactly as [`ReplyTo::wrap`] writes it.
#[must_use]
pub fn split(text: &str) -> Option<Replied<'_>> {
    let rest = text.strip_prefix(HEAD)?;
    let (head, mut rest) = rest.split_once('\n')?;
    let (author, at) = parse_head(head.strip_suffix('\r').unwrap_or(head))?;
    let mut quote = Vec::new();
    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(quoted) = line.strip_prefix('>') {
            quote.push(quoted.strip_prefix(' ').unwrap_or(quoted));
            if after.is_empty() {
                return Some(Replied {
                    author,
                    at,
                    quote,
                    body: "",
                });
            }
            rest = after;
        } else if line.is_empty() {
            return Some(Replied {
                author,
                at,
                quote,
                body: after,
            });
        } else {
            // A quote must end on a blank line before the body.
            return None;
        }
    }
}

/// What the user wrote in `text`: past its reply head, or all of it.
#[must_use]
pub fn body(text: &str) -> &str {
    split(text).map_or(text, |replied| replied.body)
}

/// The author and time of a head line past [`HEAD`], up to its `:`.
fn parse_head(head: &str) -> Option<(&str, Option<&str>)> {
    let named = head.strip_suffix(':')?;
    let (author, at) = match named.strip_suffix(')').and_then(|n| n.rsplit_once(" (")) {
        Some((author, at)) => (author, Some(at)),
        None => (named, None),
    };
    (!author.trim().is_empty()).then_some((author, at))
}

/// `text` on one line: its line breaks as spaces.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first of `lines` with words on it, trimmed; empty when none has.
fn first_words<'a>(mut lines: impl Iterator<Item = &'a str>) -> &'a str {
    lines
        .find(|line| !line.trim().is_empty())
        .map_or("", str::trim)
}

/// `text` cut to [`MOST_LINES`] lines and [`MOST_CHARS`] characters, at
/// a word where it can, with `…` after a cut and a fence left open
/// closed.
fn cut(text: &str) -> String {
    let lines: Vec<&str> = text.trim_matches('\n').lines().map(str::trim_end).collect();
    let mut kept: Vec<String> = Vec::new();
    let mut left = MOST_CHARS;
    let mut was_cut = false;
    for (index, line) in lines.iter().enumerate() {
        if index == MOST_LINES {
            was_cut = true;
            break;
        }
        let count = line.chars().count();
        if count > left {
            kept.push(cut_line(line, left));
            was_cut = true;
            break;
        }
        // A line break counts as a character too.
        left = left.saturating_sub(count + 1);
        kept.push((*line).to_string());
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    if was_cut {
        match kept.last_mut() {
            Some(last) => last.push(CUT),
            None => kept.push(CUT.to_string()),
        }
    }
    let fences = (kept.iter())
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    if fences % 2 == 1 {
        kept.push("```".to_string());
    }
    kept.join("\n")
}

/// The first `room` characters of `line`, back to the last word break
/// before them when there is one.
fn cut_line(line: &str, room: usize) -> String {
    let end = line
        .char_indices()
        .nth(room)
        .map_or(line.len(), |(at, _)| at);
    let head = &line[..end];
    let at_word = match head.rfind(char::is_whitespace) {
        Some(space) if space > 0 => &head[..space],
        _ => head,
    };
    at_word.trim_end().to_string()
}
