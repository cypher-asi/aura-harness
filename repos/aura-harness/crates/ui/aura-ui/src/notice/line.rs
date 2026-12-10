//! A system notice as both chats draw it: a line led by its kind's
//! label, with its key facts (queue ids, PR numbers, agent codes,
//! branches, paths, commit hashes) set apart and its long web addresses
//! shortened.
//!
//! ## How a notice is read
//!
//! - A notice whose text starts with a known kind's prefix
//!   ([`NoticeKind::prefix`], `Merge queue: `) is of that kind; the
//!   prefix becomes its label and leaves the text. Any other notice is
//!   [`NoticeKind::Other`] and has no label.
//! - Its lines are kept apart, blank ones left out; a `- ` line is an
//!   item and reads `• `.
//! - [`facts`] finds the words worth setting apart, never inside a web
//!   address; [`short_url`] gives a long address's short text, while the
//!   link keeps going to the whole address.
//!
//! Only how the notice is drawn changes: the text the chat holds, copies
//! and saves stays as it was sent.

use std::ops::Range;

/// What a notice is about, by the prefix its text starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum NoticeKind {
    /// The merge queue: entries queued, testing, landed, failed, parked
    MergeQueue,
    /// The local checkout following origin
    LocalGit,
    /// Signing in to a plan or provider
    SignIn,
    /// The OS keyring: locked, unlocking, unlocked
    Keyring,
    /// Anything else the harness says
    Other,
}

impl NoticeKind {
    /// The kinds that have a label.
    const LABELLED: [Self; 4] = [
        Self::MergeQueue,
        Self::LocalGit,
        Self::SignIn,
        Self::Keyring,
    ];

    /// The label the chat leads the notice with; `None` for
    /// [`NoticeKind::Other`].
    #[must_use]
    pub const fn label(self) -> Option<&'static str> {
        match self {
            Self::MergeQueue => Some("Merge queue"),
            Self::LocalGit => Some("Local git"),
            Self::SignIn => Some("Sign-in"),
            Self::Keyring => Some("Keyring"),
            Self::Other => None,
        }
    }

    /// What a notice of this kind's text starts with.
    #[must_use]
    pub const fn prefix(self) -> Option<&'static str> {
        match self {
            Self::MergeQueue => Some("Merge queue: "),
            Self::LocalGit => Some("Local git: "),
            Self::SignIn => Some("Sign-in: "),
            Self::Keyring => Some("Keyring: "),
            Self::Other => None,
        }
    }
}

/// A notice's text as the chat lays it out.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NoticeText {
    pub kind: NoticeKind,
    /// Its lines, past the kind's prefix, without blank ones; an item's
    /// `- ` reads `• `
    pub lines: Vec<String>,
}

impl NoticeText {
    /// `content`, a notice the harness put in the chat, read.
    #[must_use]
    pub fn of(content: &str) -> Self {
        let content = content.trim_start();
        let (kind, rest) = NoticeKind::LABELLED
            .into_iter()
            .find_map(|kind| {
                let prefix = kind.prefix()?;
                content.strip_prefix(prefix).map(|rest| (kind, rest))
            })
            .unwrap_or((NoticeKind::Other, content));
        let lines = rest
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| match line.strip_prefix("- ") {
                Some(item) => format!("• {}", item.trim_start()),
                None => line.to_string(),
            })
            .collect();
        Self { kind, lines }
    }
}

/// Addresses longer than this many characters are shown short.
const LONG_URL: usize = 48;

/// Most characters of a short address's host and path, before its `…`.
const SHORT_URL: usize = 40;

/// The short text of `url`, a web address, when it is longer than
/// [`LONG_URL`]: its host and path without the scheme, query or
/// fragment, cut to [`SHORT_URL`] characters, then `…`. `None` when it
/// is short enough to show whole.
#[must_use]
pub fn short_url(url: &str) -> Option<String> {
    if url.chars().count() <= LONG_URL {
        return None;
    }
    let rest = without_scheme(url);
    let place = rest.split(['?', '#']).next().unwrap_or(rest);
    let place = place.trim_end_matches('/');
    let mut short: String = place.chars().take(SHORT_URL).collect();
    if short.is_empty() {
        short = rest.chars().take(SHORT_URL).collect();
    }
    short.push('…');
    Some(short)
}

/// `url` past its `http://` or `https://`, whatever its case.
fn without_scheme(url: &str) -> &str {
    ["https://", "http://"]
        .into_iter()
        .find_map(|scheme| {
            let head = url.get(..scheme.len())?;
            head.eq_ignore_ascii_case(scheme)
                .then(|| &url[scheme.len()..])
        })
        .unwrap_or(url)
}

/// What may open a word around a fact and is not part of it.
const OPENERS: &[char] = &['(', '[', '"', '\'', '`', '<'];

/// What may close a word after a fact, or end its sentence.
const CLOSERS: &[char] = &[
    ')', ']', '"', '\'', '`', '>', ',', '.', ';', ':', '!', '?', '…',
];

/// The byte ranges of `text` that are key facts: queue ids (`q1077`), PR
/// numbers (`#575`), agent codes (`RUS409`), branches and paths
/// (`aura/x`, `/home/n3o/code`), and commit hashes (`35407dd5`). A web
/// address is never one, nor any part of it.
#[must_use]
pub fn facts(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                start = None;
                found.extend(fact_in(text, from..at));
            }
            _ => {}
        }
    }
    found
}

/// The fact the word at `word` of `text` holds, without what opens or
/// closes it.
fn fact_in(text: &str, word: Range<usize>) -> Option<Range<usize>> {
    let raw = text.get(word.clone())?;
    if raw.contains("://") {
        return None;
    }
    let inner = raw.trim_start_matches(OPENERS);
    let from = word.start + (raw.len() - inner.len());
    let inner = inner.trim_end_matches(CLOSERS);
    let fact = from..from + inner.len();
    is_fact(inner).then_some(fact)
}

/// Whether `word`, its punctuation gone, is a key fact.
fn is_fact(word: &str) -> bool {
    is_queue_id(word) || is_pr(word) || is_agent_code(word) || is_path(word) || is_hash(word)
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `q1077`
fn is_queue_id(word: &str) -> bool {
    word.strip_prefix('q').is_some_and(all_digits)
}

/// `#575`
fn is_pr(word: &str) -> bool {
    word.strip_prefix('#').is_some_and(all_digits)
}

/// `RUS409`, `COO2`: two to five capitals, then digits.
fn is_agent_code(word: &str) -> bool {
    let letters = word.bytes().take_while(u8::is_ascii_uppercase).count();
    (2..=5).contains(&letters) && all_digits(&word[letters..])
}

/// `aura/fix-rus1`, `origin/main`, `/home/n3o/code/aura-harness`,
/// `src/app.rs`: a slash between names, nothing a sentence would hold.
fn is_path(word: &str) -> bool {
    let named = word
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b'+'));
    named && word.len() > 2 && word.contains('/') && word.bytes().any(|b| b.is_ascii_alphabetic())
}

/// `35407dd5`: 7 to 40 lowercase hex digits, at least one a digit and
/// one a letter, so a plain number is none.
fn is_hash(word: &str) -> bool {
    (7..=40).contains(&word.len())
        && word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && word.bytes().any(|b| b.is_ascii_digit())
        && word.bytes().any(|b| b.is_ascii_alphabetic())
}
