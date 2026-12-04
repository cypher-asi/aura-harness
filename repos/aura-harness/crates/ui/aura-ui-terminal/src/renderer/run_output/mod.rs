//! How a line of a merge run's output reads, in every view that shows
//! one: the merge over the chat, the merge runner's panel and the feed
//! under each step of a run's `LIVE` section.
//!
//! A line is first tidied for the screen ([`shown_text`]): runner paths
//! cut to the path in the repo ([`short_paths`]) and a step's header
//! made compact. The raw output is never changed; copying the run gives
//! it as it came.
//!
//! The shown text is then read in two tiers and failures
//! ([`tiers`]): what matters (the step, the crate compiled, a test and
//! its result, a warning) in [`Tier::Primary`], what supports it (verbs,
//! versions, paths, times, hashes, flags) in [`Tier::Secondary`], and an
//! error or a failure whole in [`Tier::Failure`]. [`OutputLook`] gives
//! each its style: the panel's `text`, `design::terminal_text` and
//! `error`. A line's leading indent is not styled.

mod paths;
#[cfg(test)]
mod tests;

pub(crate) use paths::short_paths;

use crate::design::terminal_text;
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::Span;
use std::borrow::Cow;
use std::ops::Range;

/// What the queue starts a step's header with (`▸ build · … · 21:29:36`).
const STEP_MARK: &str = "▸ ";
/// What separates the parts of a step's header.
const SEPARATOR: &str = " · ";
/// What the queue's check script starts its own lines with.
const CHECK_PREFIX: &str = "queue-check: ";
/// How a line that failed starts.
const FAILURE_STARTS: [&str; 5] = [
    "error:",
    "error[",
    "test result: FAILED",
    "failed:",
    "FAILED",
];
/// A summary of a run's tests, which reads in full.
const SUMMARY_STARTS: [&str; 3] = ["test result:", "Summary ", "Starting "];
/// nextest's verdicts for a test that failed.
const NEXTEST_FAILURES: [&str; 4] = ["FAIL", "TIMEOUT", "ABORT", "LEAK-FAIL"];

/// How a piece of an output line reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tier {
    /// What matters: the step, the crate, the test, its result
    Primary,
    /// What supports it: verbs, versions, paths, times, flags
    Secondary,
    /// An error or a failure
    Failure,
}

/// The style of each [`Tier`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OutputLook {
    pub primary: Style,
    pub secondary: Style,
    pub failure: Style,
}

impl OutputLook {
    /// The tiers in `theme`: `text`, secondary terminal text, `error`.
    pub(crate) fn of(theme: &Theme) -> Self {
        Self {
            primary: Style::default().fg(theme.colors.text),
            secondary: terminal_text(theme, Style::default()),
            failure: Style::default().fg(theme.colors.error),
        }
    }

    const fn style(self, tier: Tier) -> Style {
        match tier {
            Tier::Primary => self.primary,
            Tier::Secondary => self.secondary,
            Tier::Failure => self.failure,
        }
    }
}

/// `raw` as the views show it: runner paths shortened, and a step's
/// header without its step's name said twice (`▸ build · build: bash …`
/// reads `▸ build · bash …`). Borrowed when there is nothing to tidy.
pub(crate) fn shown_text(raw: &str) -> Cow<'_, str> {
    let short = short_paths(raw);
    match compact_header(&short) {
        Some(compact) => Cow::Owned(compact),
        None => short,
    }
}

/// A step's header without the step's name repeated before what it
/// says; `None` when `line` is no such header.
fn compact_header(line: &str) -> Option<String> {
    let rest = line.strip_prefix(STEP_MARK)?;
    let (step, said) = rest.split_once(SEPARATOR)?;
    let said = said.strip_prefix(step)?.strip_prefix(": ")?;
    Some(format!("{STEP_MARK}{step}{SEPARATOR}{said}"))
}

/// `text`, a shown line, as spans in `look`: its indent unstyled, each
/// piece in its tier's style.
pub(crate) fn styled(text: &str, look: OutputLook) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut at = 0;
    for (range, tier) in tiers(text) {
        if range.start > at {
            spans.push(Span::raw(text[at..range.start].to_string()));
        }
        spans.push(Span::styled(
            text[range.clone()].to_string(),
            look.style(tier),
        ));
        at = range.end;
    }
    if at < text.len() {
        spans.push(Span::raw(text[at..].to_string()));
    }
    spans
}

/// The pieces of `text` after its indent, each with its tier, in order
/// and covering the rest of the line.
pub(crate) fn tiers(text: &str) -> Vec<(Range<usize>, Tier)> {
    let body = text.trim_start();
    let indent = text.len() - body.len();
    let cuts = step_header(body)
        .or_else(|| is_failure(body).then(|| vec![(body.len(), Tier::Failure)]))
        .or_else(|| reads_whole(body).then(|| vec![(body.len(), Tier::Primary)]))
        .or_else(|| libtest_line(body))
        .or_else(|| nextest_line(body))
        .or_else(|| cargo_status(text, body))
        .or_else(|| check_command(body))
        .unwrap_or_else(|| plain_line(body));
    let mut pieces = Pieces {
        at: indent,
        list: Vec::new(),
    };
    for (end, tier) in cuts {
        pieces.push(indent + end, tier);
    }
    pieces.list
}

/// Pieces of a line built left to right, neighbours of one tier joined.
struct Pieces {
    at: usize,
    list: Vec<(Range<usize>, Tier)>,
}

impl Pieces {
    /// The text from where the last piece ended to `end` in `tier`.
    fn push(&mut self, end: usize, tier: Tier) {
        if end <= self.at {
            return;
        }
        match self.list.last_mut() {
            Some((range, last)) if *last == tier && range.end == self.at => range.end = end,
            _ => self.list.push((self.at..end, tier)),
        }
        self.at = end;
    }
}

/// Where each piece of a line's body ends, with its tier.
type Cuts = Vec<(usize, Tier)>;

/// `▸ step · said · 21:29:36`: the step, then what it said and when; a
/// run that did not land, whole as a failure.
fn step_header(body: &str) -> Option<Cuts> {
    let rest = body.strip_prefix(STEP_MARK)?;
    if rest.starts_with("did not land") {
        return Some(vec![(body.len(), Tier::Failure)]);
    }
    let name_end = rest
        .find(SEPARATOR)
        .map_or(body.len(), |at| STEP_MARK.len() + at);
    Some(vec![
        (name_end, Tier::Primary),
        (body.len(), Tier::Secondary),
    ])
}

/// Whether `body` says something failed: a compiler error, a failed
/// test, a panic, a count of failures, or the queue's own `failed:`.
fn is_failure(body: &str) -> bool {
    FAILURE_STARTS.iter().any(|start| body.starts_with(start))
        || body.ends_with(" ... FAILED")
        || body.contains("' panicked at")
        || is_nextest_failure(body)
        || counts_failures(body)
}

/// nextest's line for a test that failed: `FAIL [ 0.01s] …`, a signal
/// (`SIGSEGV`), a timeout, or the feed's `FAIL: name`.
fn is_nextest_failure(body: &str) -> bool {
    let verdict = body
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches(':');
    let signal = verdict.len() > 3
        && verdict.starts_with("SIG")
        && verdict.bytes().all(|b| b.is_ascii_uppercase());
    NEXTEST_FAILURES.contains(&verdict) || signal
}

/// Whether `body` counts one failure or more: `1 failed`, `2 failed;`.
fn counts_failures(body: &str) -> bool {
    let words = body.split_whitespace();
    words.clone().zip(words.skip(1)).any(|(count, word)| {
        word.trim_end_matches(|c: char| !c.is_alphanumeric()) == "failed"
            && count.parse::<u64>().is_ok_and(|n| n > 0)
    })
}

/// A line read in full: a warning, or a summary of the tests.
fn reads_whole(body: &str) -> bool {
    let running_tests = body
        .strip_prefix("running ")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    body.starts_with("warning:")
        || body.starts_with("warning[")
        || SUMMARY_STARTS.iter().any(|start| body.starts_with(start))
        || running_tests
}

/// libtest's `test name ... ok`: the name, around it its verdict.
fn libtest_line(body: &str) -> Option<Cuts> {
    let rest = body.strip_prefix("test ")?;
    let name_end = "test ".len() + rest.find(" ... ")?;
    Some(vec![
        ("test ".len(), Tier::Secondary),
        (name_end, Tier::Primary),
        (body.len(), Tier::Secondary),
    ])
}

/// nextest's `PASS [ 0.004s] (12/2115) binary name`: the verdict and
/// its bracketed time and count, then the binary and the test.
fn nextest_line(body: &str) -> Option<Cuts> {
    let verdict_end = body.find(' ')?;
    let verdict = &body[..verdict_end];
    let is_verdict =
        verdict.len() >= 3 && verdict.bytes().all(|b| b.is_ascii_uppercase() || b == b'-');
    if !is_verdict || !body[verdict_end..].trim_start().starts_with('[') {
        return None;
    }
    let mut end = verdict_end;
    for (open, close) in [('[', ']'), ('(', ')')] {
        let rest = &body[end..];
        if rest.trim_start().starts_with(open) {
            end += rest.find(close)? + 1;
        }
    }
    Some(vec![(end, Tier::Secondary), (body.len(), Tier::Primary)])
}

/// A build tool's status line, `   Compiling name v0.1.0 (path)`: the
/// verb, the name, then its version and path.
fn cargo_status(text: &str, body: &str) -> Option<Cuts> {
    let (_, verb, rest) = status_verb(text)?;
    let name = rest.split(' ').next().unwrap_or_default();
    let name_end = verb.len() + 1 + name.len();
    Some(vec![
        (verb.len(), Tier::Secondary),
        (name_end.min(body.len()), Tier::Primary),
        (body.len(), Tier::Secondary),
    ])
}

/// The check script's own line, `queue-check: harness: cargo build
/// --lib -p a -p b`: what it does up to the first flag, and the rest.
fn check_command(body: &str) -> Option<Cuts> {
    let rest = body.strip_prefix(CHECK_PREFIX)?;
    let flag = rest
        .find(" -")
        .map_or(body.len(), |at| CHECK_PREFIX.len() + at);
    Some(vec![
        (CHECK_PREFIX.len(), Tier::Secondary),
        (flag, Tier::Primary),
        (body.len(), Tier::Secondary),
    ])
}

/// Any other line: its words, the paths, versions, clock times and
/// hashes among them in the secondary tier. The space between two words
/// goes with the first.
fn plain_line(body: &str) -> Cuts {
    let mut cuts = Vec::new();
    let mut tier = Tier::Primary;
    for word in words(body) {
        cuts.push((word.start, tier));
        tier = if is_detail(&body[word.clone()]) {
            Tier::Secondary
        } else {
            Tier::Primary
        };
        cuts.push((word.end, tier));
    }
    cuts.push((body.len(), tier));
    cuts
}

/// The byte ranges of `text`'s words, between whitespace.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(from)) => {
                words.push(from..at);
                start = None;
            }
            (false, None) => start = Some(at),
            _ => {}
        }
    }
    if let Some(from) = start {
        words.push(from..text.len());
    }
    words
}

/// Whether `word` is detail rather than what a line says: a path, a
/// version (`v1.2.3`), a clock time or a hex hash.
fn is_detail(word: &str) -> bool {
    let core = word.trim_matches(|c: char| "()[]{}<>'\"`,;:.".contains(c));
    let is_path = core.contains('/') && core.chars().any(char::is_alphabetic);
    let is_version = core
        .strip_prefix('v')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()) && rest.contains('.'));
    is_path || is_version || is_clock(core) || is_hash(core)
}

/// `21:29` or `21:29:36`.
fn is_clock(word: &str) -> bool {
    let parts: Vec<&str> = word.split(':').collect();
    (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit()))
}

/// A commit or other hash: 7 hex digits or more, letters and digits
/// both, so neither a number nor a word reads as one.
fn is_hash(word: &str) -> bool {
    word.len() >= 7
        && word.bytes().all(|b| b.is_ascii_hexdigit())
        && word.bytes().any(|b| b.is_ascii_digit())
        && word.bytes().any(|b| b.is_ascii_alphabetic())
}

/// A status verb as build tools print it, right-aligned after spaces:
/// `   Compiling tokio v1.49.0`, `  Downloaded serde`, `    Finished`.
/// Its indent, the verb, and what follows the verb.
pub(crate) fn status_verb(text: &str) -> Option<(&str, &str, &str)> {
    let body = text.trim_start();
    let indent = &text[..text.len() - body.len()];
    let (verb, rest) = body.split_once(' ').unwrap_or((body, ""));
    let mut chars = verb.chars();
    let looks_like = chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_lowercase() || c == '-')
        && (verb.ends_with("ing") || verb.ends_with("ed") || verb == "Fresh");
    (!indent.is_empty() && verb.len() >= 4 && looks_like).then_some((indent, verb, rest))
}
