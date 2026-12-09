//! Changelog fragments: one file per change in `changelog.d/`, put into
//! `CHANGELOG.md` at release time.
//!
//! Every change used to add its entry at the top of `CHANGELOG.md`'s
//! `[Unreleased]` section, so nearly every pair of parallel branches
//! conflicted there. Now a change adds `changelog.d/<slug>.md` instead
//! ([`fragment_name`]), a file no other branch writes, and a release
//! puts the fragments under `## [Unreleased]` ([`assemble`]) and deletes
//! them (`aura changelog --write`).
//!
//! A fragment holds what an entry always held:
//!
//! ```markdown
//! ### What changed, as a title
//!
//! ##### Fixed
//!
//! - What the user sees now.
//! ```
//!
//! The repo holds several projects, each with its own fragments and
//! changelog ([`Project`]), each in its own folder under `repos/`:
//! `repos/aura-harness/changelog.d/` and `CHANGELOG.md`, and the same in
//! `repos/aura-gateway/`, `repos/aura-db/`, `repos/zui/`,
//! `repos/z-billing/` and `repos/aura-api/`. Everything
//! below works on one project's pair;
//! callers run it once per project.
//!
//! ## Invariants
//!
//! - Assembly is pure and keeps the changelog's text outside the new
//!   block byte for byte; the fragments go in the order given (the
//!   caller puts the newest first).
//! - `README.md` in the folder is not a fragment, nor is any file that
//!   doesn't end in `.md`.
//! - An entry lives in one place: a fragment whose `### ` title is also
//!   an entry under `[Unreleased]` is a duplicate ([`duplicates`]), and
//!   assembly refuses it rather than list the change twice. Edits that
//!   bypass `git_ship` (direct merges, hand-resolved conflicts) can add
//!   one; [`check`] and `aura changelog --check` find them.
//!
//! ## Failure modes
//!
//! A changelog with no `## [Unreleased]` heading, an empty fragment, one
//! that doesn't start with a `### ` title, or one that duplicates an
//! `[Unreleased]` entry fails assembly with the fragment's name; nothing
//! is written then.

use std::path::{Path, PathBuf};
use thiserror::Error;

mod project;
pub use project::{Project, PROJECTS};

/// The harness's fragment folder, relative to the repo's top (see
/// [`Project`] for the gateway's).
pub const FRAGMENT_DIR: &str = Project::HARNESS.fragment_dir;
/// The harness's changelog, relative to the repo's top.
pub const CHANGELOG_FILE: &str = Project::HARNESS.changelog;
/// The heading fragments go under.
pub const UNRELEASED: &str = "## [Unreleased]";
/// The file in [`FRAGMENT_DIR`] that explains it, never a fragment.
pub const README: &str = "README.md";

/// Why fragments could not be read or assembled.
#[derive(Debug, Error)]
pub enum ChangelogError {
    /// A file or folder couldn't be read.
    #[error("{path}: {source}")]
    Io {
        /// What was being read
        path: String,
        /// The underlying error
        source: std::io::Error,
    },
    /// The changelog has no `## [Unreleased]` heading to put them under.
    #[error("{CHANGELOG_FILE} has no `{UNRELEASED}` heading")]
    NoUnreleased,
    /// A fragment is empty.
    #[error("changelog fragment {0} is empty")]
    Empty(String),
    /// A fragment doesn't start with a `### ` title.
    #[error("changelog fragment {0} must start with a `### ` title")]
    NoTitle(String),
    /// Entries are both in fragments and under `[Unreleased]`.
    #[error(
        "{} already under `{UNRELEASED}` in {CHANGELOG_FILE}; keep each entry in one place \
         (delete it from {CHANGELOG_FILE} and keep the fragment): {}",
        if .0.len() == 1 { "a fragment's entry is" } else { "fragments' entries are" },
        .0.iter().map(Duplicate::to_string).collect::<Vec<_>>().join("; ")
    )]
    Duplicates(Vec<Duplicate>),
}

/// An entry that is both in a fragment and under `[Unreleased]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Duplicate {
    /// The fragment's file name
    pub fragment: String,
    /// The entry's `### ` title, as the fragment has it
    pub title: String,
}

impl std::fmt::Display for Duplicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{FRAGMENT_DIR}/{} \"{}\"", self.fragment, self.title)
    }
}

/// One fragment: its file name in [`FRAGMENT_DIR`] and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fragment {
    /// File name, such as `fewer-merge-conflicts-rus204.md`
    pub name: String,
    /// Its contents
    pub text: String,
}

impl Fragment {
    /// The fragments in `dir`, by file name; none when `dir` doesn't
    /// exist.
    ///
    /// # Errors
    /// `dir` or a fragment in it can't be read.
    pub fn read_dir(dir: &Path) -> Result<Vec<Self>, ChangelogError> {
        let listed = match std::fs::read_dir(dir) {
            Ok(listed) => listed,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(dir, e)),
        };
        let mut paths = Vec::new();
        for item in listed {
            let path = item.map_err(|e| io(dir, e))?.path();
            if path.is_file() && is_fragment_name(&path) {
                paths.push(path);
            }
        }
        paths.sort();
        paths
            .into_iter()
            .map(|path| {
                let text = std::fs::read_to_string(&path).map_err(|e| io(&path, e))?;
                Ok(Self {
                    name: file_name(&path),
                    text,
                })
            })
            .collect()
    }

    /// The fragment's text, checked: trimmed, and starting with a title.
    ///
    /// # Errors
    /// It is empty or has no `### ` title first.
    pub fn block(&self) -> Result<&str, ChangelogError> {
        let text = self.text.trim();
        if text.is_empty() {
            return Err(ChangelogError::Empty(self.name.clone()));
        }
        if !text.starts_with("### ") {
            return Err(ChangelogError::NoTitle(self.name.clone()));
        }
        Ok(text)
    }
}

/// Whether `path` names a fragment: a `.md` file other than the README.
#[must_use]
pub fn is_fragment_name(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "md") && file_name(path) != README
}

/// Whether `path`, relative to the repo's top, is a fragment of any
/// project ([`Project::is_fragment_path`] for one).
#[must_use]
pub fn is_fragment_path(path: &str) -> bool {
    PROJECTS
        .into_iter()
        .any(|project| project.is_fragment_path(path))
}

/// The fragment file a change on `branch` adds: the branch's last path
/// segment, with anything but letters, digits, `-`, `_` and `.` turned
/// into `-`, then `.md` (`aura/fix-x-rus1` gives `fix-x-rus1.md`).
#[must_use]
pub fn fragment_name(branch: &str) -> String {
    let last = branch.rsplit('/').next().unwrap_or(branch);
    let slug: String = last
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches(|c| c == '-' || c == '.');
    if slug.is_empty() {
        "change.md".to_string()
    } else {
        format!("{slug}.md")
    }
}

/// The block the fragments make, in the order given, separated by blank
/// lines; empty for no fragments.
///
/// # Errors
/// A fragment is empty or has no title.
pub fn section(fragments: &[Fragment]) -> Result<String, ChangelogError> {
    let blocks = fragments
        .iter()
        .map(Fragment::block)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(blocks.join("\n\n"))
}

/// `changelog` with the fragments, in the order given, at the top of its
/// `[Unreleased]` section. Unchanged when there are none.
///
/// # Errors
/// As [`check`].
pub fn assemble(changelog: &str, fragments: &[Fragment]) -> Result<String, ChangelogError> {
    check(changelog, fragments)?;
    let block = section(fragments)?;
    let (before, after) = split_at_unreleased(changelog)?;
    if block.is_empty() {
        return Ok(changelog.to_string());
    }
    let rest = after.trim_start_matches(['\n', '\r']);
    let mut out = String::with_capacity(changelog.len() + block.len() + 4);
    out.push_str(before);
    out.push_str("\n\n");
    out.push_str(&block);
    out.push('\n');
    if !rest.is_empty() {
        out.push('\n');
        out.push_str(rest);
    }
    Ok(out)
}

/// Check that `fragments` can go into `changelog`: it has a
/// `## [Unreleased]` heading, every fragment has a title, and no entry is
/// in both ([`duplicates`]).
///
/// # Errors
/// There is no `## [Unreleased]` heading, a fragment is empty or has no
/// title, or entries are duplicated ([`ChangelogError::Duplicates`]).
pub fn check(changelog: &str, fragments: &[Fragment]) -> Result<(), ChangelogError> {
    section(fragments)?;
    let found = duplicates(changelog, fragments)?;
    if found.is_empty() {
        Ok(())
    } else {
        Err(ChangelogError::Duplicates(found))
    }
}

/// The fragment entries whose `### ` title is also an entry under
/// `changelog`'s `[Unreleased]`, in fragment order. Titles match ignoring
/// case and runs of whitespace.
///
/// # Errors
/// `changelog` has no `## [Unreleased]` heading.
pub fn duplicates(
    changelog: &str,
    fragments: &[Fragment],
) -> Result<Vec<Duplicate>, ChangelogError> {
    let (_, after) = split_at_unreleased(changelog)?;
    // `[Unreleased]` ends at the next `## ` heading, the latest release.
    let section = after
        .find("\n## ")
        .and_then(|end| after.get(..end))
        .unwrap_or(after);
    let unreleased: std::collections::HashSet<String> = titles(section).map(normalized).collect();
    let mut found = Vec::new();
    for fragment in fragments {
        for title in titles(&fragment.text) {
            if unreleased.contains(&normalized(title)) {
                found.push(Duplicate {
                    fragment: fragment.name.clone(),
                    title: title.to_string(),
                });
            }
        }
    }
    Ok(found)
}

/// The `### ` entry titles in `text`.
fn titles(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("### "))
        .map(str::trim)
        .filter(|title| !title.is_empty())
}

/// `title` lower-cased with its whitespace runs made single spaces.
fn normalized(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// `changelog` cut at the end of its `## [Unreleased]` heading line.
fn split_at_unreleased(changelog: &str) -> Result<(&str, &str), ChangelogError> {
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        let end = offset + line.trim_end_matches(['\n', '\r']).len();
        if line.trim_end() == UNRELEASED {
            return Ok((&changelog[..end], &changelog[end..]));
        }
        offset += line.len();
    }
    Err(ChangelogError::NoUnreleased)
}

/// `fragments` ordered newest first by `added`, each fragment's name
/// with when git added it; a fragment it doesn't have (not committed yet)
/// counts as newest. Ties keep name order.
#[must_use]
pub fn newest_first(
    mut fragments: Vec<Fragment>,
    added: &std::collections::HashMap<String, i64>,
) -> Vec<Fragment> {
    fragments.sort_by_key(|fragment| {
        std::cmp::Reverse(added.get(&fragment.name).copied().unwrap_or(i64::MAX))
    });
    fragments
}

/// The paths of `fragments` in `dir`.
#[must_use]
pub fn paths_in(dir: &Path, fragments: &[Fragment]) -> Vec<PathBuf> {
    fragments
        .iter()
        .map(|fragment| dir.join(&fragment.name))
        .collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn io(path: &Path, source: std::io::Error) -> ChangelogError {
    ChangelogError::Io {
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests;
