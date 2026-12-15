//! Files merged by union: lists every branch only adds lines to, whose
//! conflicts the queue settles itself by keeping both sides' lines
//! ([`crate::resolve`]).
//!
//! A file is a union file when the target's `.gitattributes` gives it
//! `merge=union`, or a pattern of the target's `union = [...]` in
//! `.aura/merge-queue.toml` names it ([`crate::config`]). Both are read
//! from the target's commit, never from the entry, so a push can't mark
//! its own files.
//!
//! Patterns follow the part of gitattributes' syntax a repo needs here: a
//! pattern with no `/` matches a file name at any depth; one with a `/` is
//! a path from the repo's top (a leading `/` is dropped), where `*` stays
//! within one folder and `**` crosses folders.
//!
//! `.gitattributes` alone also makes `git merge` (an agent's, and the
//! queue's own) union the file, so it seldom conflicts at all; the queue's
//! key covers only the queue's merge, and an agent pulling the target
//! still sees the conflict. Prefer `.gitattributes`.

use crate::config::{union_in, CONFIG_PATH};
use crate::git;
use glob::{MatchOptions, Pattern};
use std::path::Path;
use std::time::Duration;

/// The attributes file read from the target's commit.
pub const ATTRIBUTES_PATH: &str = ".gitattributes";

/// How patterns match: `*` never crosses a `/`.
const OPTIONS: MatchOptions = MatchOptions {
    case_sensitive: true,
    require_literal_separator: true,
    require_literal_leading_dot: false,
};

/// One pattern: a file name at any depth, or a path from the top.
#[derive(Debug, Clone)]
enum Rule {
    Name(Pattern),
    Path(Pattern),
}

impl Rule {
    fn parse(pattern: &str) -> Option<Self> {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return None;
        }
        let rule = if pattern.contains('/') {
            Self::Path(Pattern::new(pattern.trim_start_matches('/')).ok()?)
        } else {
            Self::Name(Pattern::new(pattern).ok()?)
        };
        Some(rule)
    }

    fn matches(&self, path: &str) -> bool {
        match self {
            Self::Name(pattern) => {
                let name = path.rsplit('/').next().unwrap_or(path);
                pattern.matches_with(name, OPTIONS)
            }
            Self::Path(pattern) => pattern.matches_with(path, OPTIONS),
        }
    }
}

/// Which files of a repo are merged by union.
#[derive(Debug, Clone, Default)]
pub struct UnionFiles {
    rules: Vec<Rule>,
}

impl UnionFiles {
    /// No file.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The files `patterns` name (the queue config's `union`) and those
    /// `attributes` (a `.gitattributes`' text) gives `merge=union`. A
    /// pattern that isn't a valid glob is skipped.
    #[must_use]
    pub fn new(patterns: &[String], attributes: Option<&str>) -> Self {
        let mut rules: Vec<Rule> = patterns.iter().filter_map(|p| Rule::parse(p)).collect();
        rules.extend(
            attributes
                .into_iter()
                .flat_map(union_patterns)
                .filter_map(Rule::parse),
        );
        Self { rules }
    }

    /// The union files of the commit `rev` of the repo at `dir`: its
    /// `.gitattributes` and its queue config, either missing meaning none.
    ///
    /// # Errors
    /// git can't run.
    pub async fn at(dir: &Path, rev: &str, timeout: Duration) -> Result<Self, crate::QueueError> {
        let attributes = show(dir, rev, ATTRIBUTES_PATH, timeout).await?;
        let config = show(dir, rev, CONFIG_PATH, timeout).await?;
        let patterns = config.as_deref().map(union_in).unwrap_or_default();
        Ok(Self::new(&patterns, attributes.as_deref()))
    }

    /// Whether `path` (from the repo's top) is merged by union.
    #[must_use]
    pub fn matches(&self, path: &str) -> bool {
        self.rules.iter().any(|rule| rule.matches(path))
    }

    /// Whether no file is.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// The patterns of `attributes`' lines that set `merge=union`.
fn union_patterns(attributes: &str) -> impl Iterator<Item = &str> {
    attributes.lines().filter_map(|line| {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        let mut fields = line.split_whitespace();
        let pattern = fields.next()?;
        fields.any(|attr| attr == "merge=union").then_some(pattern)
    })
}

/// `file` as commit `rev` has it; `None` when it has none.
async fn show(
    dir: &Path,
    rev: &str,
    file: &str,
    timeout: Duration,
) -> Result<Option<String>, crate::QueueError> {
    let spec = format!("{rev}:{file}");
    let shown = git::run(dir, &["show", &spec], timeout).await?;
    Ok(shown.ok.then_some(shown.stdout))
}

#[cfg(test)]
mod tests;
