//! What a channel's members surface in its main chat, under their own
//! names, and the rule that keeps that chat short (`docs/agents.md`,
//! "What members post in the channel").
//!
//! A member's message reaches the channel's chat (its coordinator's chat)
//! for these events only, each at most once:
//!
//! - its task's result: the opening one or two sentences of the report
//!   that answers an assignment ([`post::result_post`]), posted by the
//!   harness;
//! - its work landing in, or really failing, the merge queue
//!   ([`merge_line`], [`post::merge_post`]), posted by the harness;
//! - a blocker, a decision, something only the user can do, or a finding
//!   that changes the plan, posted by the member with `post_to_channel`
//!   ([`tool`]).
//!
//! # Invariants
//!
//! * Every member post goes through [`screen`] (the harness's merge lines
//!   are written here and only checked for repeats): at most
//!   [`MAX_CHARS`] characters, two sentences and two lines, no code
//!   fences, and no opener that reads as progress or status.
//! * The same news is posted once: [`Surfaced::claim`] refuses a text
//!   one of the member's last [`REMEMBERED`] posts already said.
//! * Coordinators and leads never post this way: a coordinator writes in
//!   its own chat, and a lead's words go to its boss.
//! * Posting never fails the member's turn: a post that can't be stored
//!   is logged and dropped.

pub(crate) mod post;
pub(crate) mod tool;

#[cfg(test)]
mod tests;

use aura_core_types::AgentId;
use aura_exec_merge_queue::{FailureKind, MergeEntry, MergeStatus};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub(crate) use post::{merge_post, result_post, review_post};
pub(crate) use tool::{offer_tool, ChannelHubTools};

/// Most characters of one post.
pub(crate) const MAX_CHARS: usize = 300;

/// Most sentences of one post.
const MAX_SENTENCES: usize = 2;

/// Most lines of one post.
const MAX_LINES: usize = 2;

/// Posts remembered per member, to refuse repeats.
const REMEMBERED: usize = 32;

/// Most characters of a merge failure's reason a post quotes.
const WHY_CHARS: usize = 160;

/// What a report that said nothing reads (the inbox's stand-in).
const NO_WORDS: &str = "(finished without a word)";

/// Openers of progress and status, which are not posted (matched on
/// whole words, case-insensitively).
const PROGRESS_OPENERS: &[&str] = &[
    "starting",
    "started on",
    "started working",
    "i'm starting",
    "i am starting",
    "still working",
    "still on it",
    "working on",
    "i'm working",
    "i am working",
    "let me",
    "i'll",
    "i will",
    "i'm going to",
    "i am going to",
    "going to",
    "about to",
    "checking",
    "looking into",
    "investigating",
    "status:",
    "status update",
    "progress:",
    "progress update",
    "update:",
    "quick update",
    "on it",
    "step",
    "now i'm",
    "now i am",
];

/// What a member posts about with `post_to_channel`. Results and merge
/// outcomes are not kinds: the harness posts those itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostKind {
    /// Something keeps the member from its work
    Blocker,
    /// A choice the member made, for the user to change
    Decision,
    /// Something only the user can do
    NeedsUser,
    /// A finding that changes the plan or was unexpected
    Finding,
}

impl PostKind {
    /// Every kind, as the tool lists them.
    pub(crate) const ALL: [Self; 4] = [
        Self::Blocker,
        Self::Decision,
        Self::NeedsUser,
        Self::Finding,
    ];

    /// The tool's word for it.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Blocker => "blocker",
            Self::Decision => "decision",
            Self::NeedsUser => "needs_user",
            Self::Finding => "finding",
        }
    }

    /// The kind `word` names.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.word() == word.trim())
    }
}

/// Why a post isn't surfaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Empty,
    TooLong,
    TooManySentences,
    Log,
    Progress,
    Repeat,
}

impl Refusal {
    /// What the member is told.
    pub(crate) const fn why(self) -> &'static str {
        match self {
            Self::Empty => "the post is empty",
            Self::TooLong => {
                "the post is over 300 characters: say it in one or two short sentences"
            }
            Self::TooManySentences => "the post is over two sentences: keep the one that matters",
            Self::Log => {
                "the post looks like a log or tool output (code, or over two lines): \
                 say what it means in a sentence"
            }
            Self::Progress => {
                "the channel doesn't take progress or status: post only a blocker, a decision, \
                 something only the user can do, or a finding that changes the plan"
            }
            Self::Repeat => "you already posted that: the channel has it",
        }
    }
}

/// `text` as it is posted, flat on one line, when it follows the rule;
/// else why not.
///
/// # Errors
///
/// The [`Refusal`] the text breaks first.
pub(crate) fn screen(text: &str) -> Result<String, Refusal> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Refusal::Empty);
    }
    if text.contains("```") || text.lines().filter(|l| !l.trim().is_empty()).count() > MAX_LINES {
        return Err(Refusal::Log);
    }
    let flat = flat(text);
    if flat.chars().count() > MAX_CHARS {
        return Err(Refusal::TooLong);
    }
    if sentence_ends(&flat).len() > MAX_SENTENCES {
        return Err(Refusal::TooManySentences);
    }
    if reads_as_progress(&flat) {
        return Err(Refusal::Progress);
    }
    Ok(flat)
}

/// `text` on one line, its runs of whitespace made single spaces.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Byte offsets just past each sentence's end in `text`: a `.`, `!` or
/// `?` (a run of them counts once) followed by a space or the end.
fn sentence_ends(text: &str) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let mut end = at + c.len_utf8();
        while let Some(&(next_at, next)) = chars.peek() {
            if !matches!(next, '.' | '!' | '?') {
                break;
            }
            end = next_at + next.len_utf8();
            chars.next();
        }
        if chars.peek().is_none_or(|&(_, next)| next.is_whitespace()) {
            ends.push(end);
        }
    }
    ends
}

/// Whether `text` opens with one of [`PROGRESS_OPENERS`].
fn reads_as_progress(text: &str) -> bool {
    let lower = text
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    PROGRESS_OPENERS.iter().any(|opener| {
        lower.strip_prefix(opener).is_some_and(|rest| {
            opener.ends_with(|c: char| !c.is_alphanumeric())
                || !rest.starts_with(|c: char| c.is_alphanumeric() || c == '\'')
        })
    })
}

/// The post a member's `report` makes: the opening one or two sentences
/// of its first paragraph, headings, list markers and emphasis dropped,
/// cut to [`MAX_CHARS`]. `None` for a report with no words.
pub(crate) fn lead_of(report: &str) -> Option<String> {
    if report.trim() == NO_WORDS {
        return None;
    }
    let paragraph = first_paragraph(report);
    if paragraph.is_empty() {
        return None;
    }
    let ends = sentence_ends(&paragraph);
    let two = ends
        .get(MAX_SENTENCES - 1)
        .map_or(paragraph.as_str(), |&end| &paragraph[..end]);
    let lead = if two.chars().count() <= MAX_CHARS {
        two.to_string()
    } else {
        let one = ends.first().map_or(two, |&end| &paragraph[..end]);
        cut(one)
    };
    Some(lead)
}

/// The first paragraph of `report` as plain text on one line: what
/// precedes its first blank line, list item or heading after some text.
/// Headings, code, and a label line ending in `:` before any text are
/// skipped.
fn first_paragraph(report: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut in_code = false;
    for line in report.lines() {
        let line = line.trim();
        if line.starts_with("```") {
            if !words.is_empty() {
                break;
            }
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let heading = line.is_empty() || line.starts_with('#');
        if (heading || is_list_item(line)) && !words.is_empty() {
            break;
        }
        if heading {
            continue;
        }
        let plain = plain(line);
        if words.is_empty() && plain.ends_with(':') {
            continue;
        }
        if !plain.is_empty() {
            words.push(plain);
        }
        // A list item stands alone: the next one is other news.
        if is_list_item(line) {
            break;
        }
    }
    words.join(" ")
}

/// Whether `line` is a Markdown list item or quote.
fn is_list_item(line: &str) -> bool {
    let numbered = line
        .split_once(". ")
        .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    numbered || ["- ", "* ", "+ ", "> "].iter().any(|m| line.starts_with(m))
}

/// `line` without its list marker and emphasis.
fn plain(line: &str) -> String {
    let mut line = line;
    if is_list_item(line) {
        line = line.split_once(' ').map_or(line, |(_, rest)| rest);
    }
    flat(&line.replace("**", "").replace("__", ""))
}

/// `text` cut to [`MAX_CHARS`] at a word, marked as cut.
fn cut(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if out.chars().count() + word.chars().count() + 2 > MAX_CHARS {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.push('…');
    out
}

/// The post for `entry`, pushed by a member, ending in the queue into
/// `target`: that it landed, or why it didn't. `None` for anything else:
/// a cancelled entry (a person did it), one a later merge superseded,
/// and one still open.
pub(crate) fn merge_line(entry: &MergeEntry, target: &str) -> Option<String> {
    let pr = entry
        .pr
        .as_ref()
        .map_or(String::new(), |pr| format!(" (#{})", pr.number));
    match entry.status {
        MergeStatus::Merged => Some(format!(
            "Landed in {target}: {} at {}{pr}.",
            entry.branch,
            entry.short_head()
        )),
        MergeStatus::Failed if entry.is_open_failure() => {
            let failure = entry.failure.as_ref();
            if failure.is_some_and(|failure| failure.kind == FailureKind::Cancelled) {
                return None;
            }
            let why = failure
                .map(|failure| failure.reason.as_str())
                .or(entry.detail.as_deref())
                .unwrap_or("no reason given");
            let why: String = why
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(WHY_CHARS)
                .collect();
            let why = why.trim().trim_end_matches('.');
            Some(format!(
                "Didn't land in {target}: {}{pr}: {why}.",
                entry.branch
            ))
        }
        _ => None,
    }
}

/// A post waiting to be stored ([`post::flush`]).
#[derive(Debug, Clone)]
struct Pending {
    member: AgentId,
    text: String,
}

/// What members surfaced lately, and posts waiting to go out; kept on
/// [`super::ChannelChat`].
#[derive(Default)]
pub(crate) struct Surfaced {
    /// Each member's last posts, as [`same_news`] compares them
    recent: Mutex<HashMap<AgentId, VecDeque<String>>>,
    /// Posts waiting, oldest first
    pending: Mutex<VecDeque<Pending>>,
    /// Held while a flush runs, so posts go out in order
    flushing: tokio::sync::Mutex<()>,
}

impl Surfaced {
    /// Whether `member` may post `text` as news: none of its last
    /// [`REMEMBERED`] posts said it. Remembers it when so.
    pub(crate) fn claim(&self, member: AgentId, text: &str) -> bool {
        let key = same_news(text);
        let mut recent = self
            .recent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let said = recent.entry(member).or_default();
        if said.contains(&key) {
            return false;
        }
        said.push_back(key);
        if said.len() > REMEMBERED {
            said.pop_front();
        }
        true
    }

    fn push(&self, pending: Pending) {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push_back(pending);
    }

    fn pop(&self) -> Option<Pending> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front()
    }
}

/// `text` as repeats are compared: its letters and digits, lowercase.
fn same_news(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
