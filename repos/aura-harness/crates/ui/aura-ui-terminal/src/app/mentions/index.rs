//! The workspace's files and folders the `@` picker offers, walked once
//! per `@` word and ranked for what is typed.

use super::gitignore::GitIgnore;
use super::{MentionCandidate, MAX_MATCHES};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Most files and folders indexed under the workspace root. A huge tree
/// would stall typing while it is walked.
const MAX_INDEXED: usize = 20_000;

/// Deepest level walked below the root.
const MAX_DEPTH: usize = 16;

/// How long a walk of the workspace is reused while one `@` word is
/// typed. A new `@` word walks again so new files show up.
const INDEX_TTL: Duration = Duration::from_secs(30);

/// Folders never offered: build output, VCS data, and installed packages
/// are huge and rarely what the user means.
const SKIPPED_DIRS: &[&str] = &[".git", "target", "node_modules"];

/// The last part of `candidate`'s path: a file's or folder's name.
fn name_of(candidate: &MentionCandidate) -> &str {
    let trimmed = candidate.path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Files and folders under one workspace root, shallowest first.
#[derive(Debug)]
pub(super) struct MentionIndex {
    root: PathBuf,
    built_at: Instant,
    pub(super) entries: Vec<MentionCandidate>,
}

impl MentionIndex {
    /// Walk `root` breadth first, skipping [`SKIPPED_DIRS`] and names the
    /// root `.gitignore` lists. Paths with whitespace are left out: a
    /// mention ends at the first blank.
    pub(super) fn build(root: &Path) -> Self {
        let ignore = GitIgnore::read(root);
        let mut entries = Vec::new();
        let mut queue = VecDeque::from([(root.to_path_buf(), String::new(), 0usize)]);
        while let Some((dir, prefix, depth)) = queue.pop_front() {
            let Ok(read_dir) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut children: Vec<(String, bool)> = read_dir
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name().to_str()?.to_string();
                    // Symlinks are listed as files and never walked, which
                    // keeps the index inside the root.
                    let is_dir = entry.file_type().ok()?.is_dir();
                    Some((name, is_dir))
                })
                .filter(|(name, is_dir)| {
                    let skipped = *is_dir && SKIPPED_DIRS.contains(&name.as_str());
                    let ignored = skipped
                        || name.contains(char::is_whitespace)
                        || ignore.matches(name, *is_dir);
                    !ignored
                })
                .collect();
            children.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
            });
            for (name, is_dir) in children {
                if entries.len() >= MAX_INDEXED {
                    return Self::finished(root, entries);
                }
                let path = format!("{prefix}{name}{}", if is_dir { "/" } else { "" });
                if is_dir && depth + 1 < MAX_DEPTH {
                    queue.push_back((dir.join(&name), path.clone(), depth + 1));
                }
                entries.push(MentionCandidate {
                    path,
                    is_dir,
                    member: None,
                    channel: None,
                });
            }
        }
        Self::finished(root, entries)
    }

    fn finished(root: &Path, entries: Vec<MentionCandidate>) -> Self {
        Self {
            root: root.to_path_buf(),
            built_at: Instant::now(),
            entries,
        }
    }

    /// Exact picker path in this workspace's cached walk (no I/O).
    pub(super) fn contains(&self, root: &Path, path: &str) -> bool {
        self.root == root && self.entries.iter().any(|entry| entry.path == path)
    }

    pub(super) fn is_fresh_for(&self, root: &Path) -> bool {
        self.root == root && self.built_at.elapsed() < INDEX_TTL
    }

    /// Best matches for `query`, best first, at most [`MAX_MATCHES`].
    pub(super) fn rank(&self, query: &str) -> Vec<MentionCandidate> {
        rank(&self.entries, query)
    }
}

/// How well a candidate matches; lower sorts first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MatchTier {
    /// The file name starts with the query
    NamePrefix,
    /// The relative path starts with the query
    PathPrefix,
    /// The file name contains the query
    NameContains,
    /// The relative path contains the query
    PathContains,
    /// The query's characters appear in order in the path
    Subsequence,
}

/// Rank `entries` for `query`: prefix matches first, then substrings,
/// then subsequences, each preferring tighter and shorter paths. An empty
/// query keeps the index order (shallowest first).
pub(super) fn rank(entries: &[MentionCandidate], query: &str) -> Vec<MentionCandidate> {
    if query.is_empty() {
        return entries.iter().take(MAX_MATCHES).cloned().collect();
    }
    let query = query.to_lowercase();
    let mut scored: Vec<((MatchTier, usize, usize), &MentionCandidate)> = entries
        .iter()
        .filter_map(|candidate| {
            let path = candidate.path.to_lowercase();
            let name = name_of(candidate).to_lowercase();
            let tier = if name.starts_with(&query) {
                MatchTier::NamePrefix
            } else if path.starts_with(&query) {
                MatchTier::PathPrefix
            } else if name.contains(&query) {
                MatchTier::NameContains
            } else if path.contains(&query) {
                MatchTier::PathContains
            } else {
                let span = subsequence_span(&path, &query)?;
                return Some(((MatchTier::Subsequence, span, path.len()), candidate));
            };
            Some(((tier, 0, path.len()), candidate))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.path.cmp(&b.1.path)));
    scored
        .into_iter()
        .take(MAX_MATCHES)
        .map(|(_, candidate)| candidate.clone())
        .collect()
}

/// Length of the shortest stretch of `text` holding `query`'s characters
/// in order, or `None` when they don't all appear.
pub(super) fn subsequence_span(text: &str, query: &str) -> Option<usize> {
    let text: Vec<char> = text.chars().collect();
    let query: Vec<char> = query.chars().collect();
    let first = *query.first()?;
    let mut best: Option<usize> = None;
    for start in (0..text.len()).filter(|&i| text[i] == first) {
        let mut want = 1;
        let mut end = start;
        for (i, &c) in text.iter().enumerate().skip(start + 1) {
            if want == query.len() {
                break;
            }
            if c == query[want] {
                want += 1;
                end = i;
            }
        }
        if want == query.len() {
            let span = end - start + 1;
            best = Some(best.map_or(span, |b| b.min(span)));
        }
    }
    best
}
