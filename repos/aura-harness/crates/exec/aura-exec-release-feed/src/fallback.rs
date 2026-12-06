//! The record a landing gets without a model: from the changelog fragment
//! it added, else from its commits, branch and files.

use crate::classify::{Classified, MAX_AREA, MAX_SUMMARY, MAX_TITLE};
use crate::input::LandingInput;
use crate::landing::Landing;
use aura_core_types::release_feed::ReleaseKind;

/// What a landing is, as well as its fragment, commits and files say.
#[must_use]
pub fn fallback(landing: &Landing, input: &LandingInput) -> Classified {
    let fragment = input
        .fragments
        .iter()
        .find_map(|(_, text)| Fragment::parse(text));
    let subject = if input.title().is_empty() {
        landing.subject.as_str()
    } else {
        input.title()
    };
    let title = fragment
        .as_ref()
        .map_or(subject, |fragment| fragment.title)
        .trim();
    let title = cut_at_word(title.trim_end_matches('.'), MAX_TITLE);
    let summary = fragment
        .as_ref()
        .and_then(|fragment| fragment.bullet.clone())
        .unwrap_or_else(|| sentence(&title));
    let kind = fragment
        .as_ref()
        .and_then(|fragment| fragment.kind)
        .unwrap_or_else(|| guess_kind(subject, landing.branch.as_deref(), &input.files));
    Classified {
        kind,
        title: if title.is_empty() {
            "Untitled change".to_string()
        } else {
            title
        },
        summary: cut_sentences(&summary, MAX_SUMMARY),
        area: area_of(&input.files),
    }
}

/// What a changelog fragment says: its `###` title, the kind its first
/// `#####` heading gives, and its first bullet.
struct Fragment<'a> {
    title: &'a str,
    kind: Option<ReleaseKind>,
    bullet: Option<String>,
}

impl<'a> Fragment<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let title = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("### "))?
            .trim();
        let kind = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("##### "))
            .and_then(
                |heading| match heading.trim().to_ascii_lowercase().as_str() {
                    "added" | "changed" => Some(ReleaseKind::Feature),
                    "fixed" | "security" => Some(ReleaseKind::Fix),
                    "removed" => Some(ReleaseKind::Chore),
                    _ => None,
                },
            );
        Some(Self {
            title,
            kind,
            bullet: first_bullet(text),
        })
    }
}

/// The first `- ` item of `text`, with the lines it wraps onto.
fn first_bullet(text: &str) -> Option<String> {
    let mut lines = text
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("- "));
    let first = lines.next()?.trim_start().strip_prefix("- ")?.trim();
    let mut bullet = first.to_string();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with("- ") || line.starts_with('#') {
            break;
        }
        bullet.push(' ');
        bullet.push_str(line);
    }
    (!bullet.is_empty()).then_some(bullet)
}

/// The kind a conventional prefix (`fix:`, `feat(ui):`), then words in
/// the branch, then the files changed say; `chore` when nothing does.
fn guess_kind(subject: &str, branch: Option<&str>, files: &[String]) -> ReleaseKind {
    let prefix = subject
        .split_once(':')
        .map(|(head, _)| head.split('(').next().unwrap_or(head).trim_end_matches('!'));
    if let Some(kind) = prefix.and_then(|prefix| prefix.parse::<ReleaseKind>().ok()) {
        return kind;
    }
    let words: Vec<&str> = branch
        .unwrap_or_default()
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .split('-')
        .collect();
    let has = |names: &[&str]| words.iter().any(|word| names.contains(word));
    let by_branch = [
        (&["fix", "bug", "bugfix", "hotfix"][..], ReleaseKind::Fix),
        (&["perf", "faster", "speed"][..], ReleaseKind::Perf),
        (&["refactor", "split", "rename"][..], ReleaseKind::Refactor),
        (&["docs", "doc"][..], ReleaseKind::Docs),
        (&["test", "tests"][..], ReleaseKind::Tests),
    ];
    if let Some((_, kind)) = by_branch.iter().find(|(names, _)| has(names)) {
        return *kind;
    }
    let only = |is: fn(&str) -> bool| !files.is_empty() && files.iter().all(|file| is(file));
    if only(|file| file.ends_with(".md")) {
        ReleaseKind::Docs
    } else if only(|file| file.contains("/tests/") || file.starts_with("tests/")) {
        ReleaseKind::Tests
    } else {
        ReleaseKind::Chore
    }
}

/// The part most of `files` are in: a crate's name without `aura-`
/// (`app`, `ui-terminal`), `docs`, or `aura` when none stands out.
fn area_of(files: &[String]) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for file in files {
        let parts: Vec<&str> = file.split('/').collect();
        let area = match parts.iter().position(|part| *part == "crates") {
            Some(at) => parts.get(at + 2).copied(),
            None if parts.contains(&"docs") => Some("docs"),
            None => None,
        };
        let Some(area) = area else { continue };
        let area = area.strip_prefix("aura-").unwrap_or(area).replace('-', " ");
        match counts.iter_mut().find(|(name, _)| *name == area) {
            Some((_, count)) => *count += 1,
            None => counts.push((area, 1)),
        }
    }
    let best = counts
        .into_iter()
        .rev()
        .max_by_key(|(_, count)| *count)
        .map_or_else(|| "aura".to_string(), |(area, _)| area);
    cut_at_word(&best, MAX_AREA)
}

/// `title` as a sentence.
fn sentence(title: &str) -> String {
    if title.ends_with(['.', '!', '?']) {
        title.to_string()
    } else {
        format!("{title}.")
    }
}

/// The first two sentences of `text`, at most `max` characters.
fn cut_sentences(text: &str, max: usize) -> String {
    let mut ends = text
        .char_indices()
        .filter(|(at, c)| {
            matches!(c, '.' | '!' | '?')
                && text[at + c.len_utf8()..].starts_with(char::is_whitespace)
        })
        .map(|(at, c)| at + c.len_utf8());
    let two = ends.nth(1).map_or(text, |end| &text[..end]);
    cut_at_word(two.trim(), max)
}

/// `text` cut at a word to at most `max` characters, `...` marking a cut.
fn cut_at_word(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(3)).collect();
    let at_word = kept
        .rsplit_once(' ')
        .map_or(kept.as_str(), |(head, _)| head);
    format!("{}...", at_word.trim_end())
}

#[cfg(test)]
mod tests;
