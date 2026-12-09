//! Whose checkout a file link means, decided where its block is laid out
//! and carried in its URL (`aura-file:<path>[:<line>]?in=<owner>,…`).
//!
//! Members name files by their path inside the project, so one path is in
//! every checkout, with different contents in each. A link's owners, best
//! first ([`link_owners`]):
//! 1. an owner written into the link: `RUS765:path` names RUS765;
//! 2. agents named in the path's sentence, nearest first, as in "the plan
//!    is at `.aura/plans/x.plan.md` in RUS765's checkout";
//! 3. the message's author;
//! 4. agents named elsewhere in its paragraph or list item, nearest first.
//!
//! So "I changed `a.rs`. RUS768 is on code blocks" opens the author's
//! copy, and the coordinator's "the plan is in RUS765's checkout, at
//! `x.md`" RUS765's. An owner is an agent's id, or a code as written; a
//! click turns each into a checkout and looks in them in order (see
//! `checkouts` and `hunt`).

use super::{file_link_target, FileTarget, FILE_LINK_SCHEME};
use crate::app::agent_links::agent_link_id;
use std::ops::Range;
use std::sync::Arc;

/// What comes between a file link's path and its owners.
pub(super) const OWNERS_MARK: &str = "?in=";

/// An agent named in a stretch of text: where, and its id.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named<'a> {
    range: Range<usize>,
    id: &'a str,
}

/// The owners of the file link at `file` in `text`, best first, once
/// each: the agents `named` in its sentence nearest first, the `author`,
/// then the other agents named, nearest first.
fn link_owners(
    text: &str,
    file: &Range<usize>,
    named: &[Named<'_>],
    author: Option<&str>,
) -> Vec<String> {
    let sentence = sentence_around(text, file);
    let mut nearest: Vec<&Named<'_>> = named.iter().collect();
    nearest.sort_by_key(|name| (distance(&name.range, file), name.range.start));
    let (inside, outside): (Vec<&Named<'_>>, Vec<&Named<'_>>) = nearest
        .into_iter()
        .partition(|name| sentence.start <= name.range.start && name.range.end <= sentence.end);
    let mut owners: Vec<String> = Vec::new();
    let ids = inside
        .iter()
        .map(|name| name.id)
        .chain(author)
        .chain(outside.iter().map(|name| name.id));
    for id in ids {
        if is_owner(id) && !owners.iter().any(|owner| owner == id) {
            owners.push(id.to_string());
        }
    }
    owners
}

/// The sentence of `text` that `file` is in: from after the last `.`,
/// `!`, `?` or `;` followed by whitespace before it, to the first after
/// it.
fn sentence_around(text: &str, file: &Range<usize>) -> Range<usize> {
    let ends = |at: usize, c: char| {
        matches!(c, '.' | '!' | '?' | ';')
            && text[at + c.len_utf8()..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
    };
    let start = text
        .get(..file.start)
        .unwrap_or_default()
        .char_indices()
        .rev()
        .find(|&(at, c)| ends(at, c))
        .map_or(0, |(at, c)| at + c.len_utf8());
    let end = text
        .get(file.end..)
        .unwrap_or_default()
        .char_indices()
        .find(|&(at, c)| ends(file.end + at, c))
        .map_or(text.len(), |(at, c)| file.end + at + c.len_utf8());
    start..end
}

/// Bytes between `a` and `b`, 0 when they touch or overlap.
fn distance(a: &Range<usize>, b: &Range<usize>) -> usize {
    if a.end <= b.start {
        b.start - a.end
    } else {
        a.start.saturating_sub(b.end)
    }
}

/// Whether `owner` may stand in a link: an agent's hex id or its code.
fn is_owner(owner: &str) -> bool {
    !owner.is_empty() && owner.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The owners after [`OWNERS_MARK`] in a link, those that may stand there.
pub(super) fn parse_owners(text: &str) -> Vec<String> {
    text.split(',')
        .filter(|owner| is_owner(owner))
        .map(str::to_string)
        .collect()
}

impl FileTarget {
    /// The link that opens this file, its owners after its path.
    pub(crate) fn url(&self) -> Arc<str> {
        let mut url = String::from(FILE_LINK_SCHEME);
        url.push_str(&self.path);
        if let Some(line) = self.line {
            url.push_str(&format!(":{line}"));
        }
        if !self.owners.is_empty() {
            url.push_str(OWNERS_MARK);
            url.push_str(&self.owners.join(","));
        }
        Arc::from(url)
    }
}

/// A link in a stretch of text: its number, where its first piece is, and
/// where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placed<'a> {
    pub(crate) link: usize,
    pub(crate) range: Range<usize>,
    pub(crate) url: &'a str,
}

/// The file links among `links`, all in `text`, whose owners change their
/// URL, each with its new URL: the agent links among them are the agents
/// named ([`link_owners`]), and `author` wrote the text.
pub(crate) fn owned_links(
    text: &str,
    links: &[Placed<'_>],
    author: Option<&str>,
) -> Vec<(usize, Arc<str>)> {
    if !links
        .iter()
        .any(|placed| placed.url.starts_with(FILE_LINK_SCHEME))
    {
        return Vec::new();
    }
    let named: Vec<Named<'_>> = links
        .iter()
        .filter_map(|placed| {
            Some(Named {
                range: placed.range.clone(),
                id: agent_link_id(placed.url)?,
            })
        })
        .collect();
    links
        .iter()
        .filter(|placed| placed.url.starts_with(FILE_LINK_SCHEME))
        .filter_map(|placed| {
            let owners = link_owners(text, &placed.range, &named, author);
            Some((placed.link, with_owners(placed.url, &owners)?))
        })
        .collect()
}

/// `url` with `owners` after the owners it names, when it is a file link
/// and they add any; `None` for any other link, or when nothing changes.
fn with_owners(url: &str, owners: &[String]) -> Option<Arc<str>> {
    let mut target = file_link_target(url)?;
    let before = target.owners.len();
    for owner in owners {
        if is_owner(owner) && !target.owners.contains(owner) {
            target.owners.push(owner.clone());
        }
    }
    (target.owners.len() > before).then(|| target.url())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owners(text: &str, path: &str, author: Option<&str>) -> Vec<String> {
        let at = text.find(path).unwrap();
        let named: Vec<Named<'_>> = ["RUS765", "RUS768", "COO2"]
            .into_iter()
            .flat_map(|code| text.match_indices(code).map(move |(at, _)| (at, code)))
            .map(|(at, code)| Named {
                range: at..at + code.len(),
                id: code,
            })
            .collect();
        link_owners(text, &(at..at + path.len()), &named, author)
    }

    #[test]
    fn the_sentence_s_agents_come_first_then_the_author_then_the_paragraph() {
        let cases: [(&str, &str, &[&str]); 5] = [
            (
                "A draft plan is at .aura/plans/x.plan.md in RUS765's own checkout.",
                ".aura/plans/x.plan.md",
                &["RUS765", "COO2"],
            ),
            (
                "I changed src/a.rs. RUS768 is changing code blocks.",
                "src/a.rs",
                &["COO2", "RUS768"],
            ),
            (
                "RUS768 wrote src/a.rs and RUS765 wrote src/b.rs.",
                "src/b.rs",
                &["RUS765", "RUS768", "COO2"],
            ),
            ("Nobody is named by src/a.rs here.", "src/a.rs", &["COO2"]),
            (
                "COO2 asked; RUS765 has src/a.rs",
                "src/a.rs",
                &["RUS765", "COO2"],
            ),
        ];
        for (text, path, want) in cases {
            assert_eq!(owners(text, path, Some("COO2")), want, "{text}");
        }
        assert!(owners("Plain src/a.rs.", "src/a.rs", None).is_empty());
    }

    #[test]
    fn a_link_carries_its_owners_after_its_path_and_line() {
        let url = "aura-file:src/a.rs:4";
        let owned = with_owners(url, &["RUS765".into(), "ab12".into()]).unwrap();
        assert_eq!(owned.as_ref(), "aura-file:src/a.rs:4?in=RUS765,ab12");
        let target = file_link_target(&owned).unwrap();
        assert_eq!(target.path, "src/a.rs");
        assert_eq!(target.line, Some(4));
        assert_eq!(target.owners, ["RUS765", "ab12"]);
        assert_eq!(with_owners(&owned, &["RUS765".into()]), None, "no change");
        let more = with_owners(&owned, &["c3".into(), "x/y".into()]).unwrap();
        assert_eq!(more.as_ref(), "aura-file:src/a.rs:4?in=RUS765,ab12,c3");
        assert_eq!(with_owners("https://x.dev", &["c3".into()]), None);
    }
}
