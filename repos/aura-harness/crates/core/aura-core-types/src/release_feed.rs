//! The release feed: one [`ReleaseRecord`] per change that landed on a
//! repo's target branch, classified by kind for the Dev app's Features
//! page (`docs/release-feed.md`).
//!
//! The types here are plain data: the store keeps them
//! (`aura_store_db::release_feed`), the UI asks for pages of them
//! ([`ReleaseFeedQuery`], [`ReleaseFeedPage`]) and the classifier writes
//! them. Times are milliseconds since the Unix epoch, as the other stores
//! keep them.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// What kind of change a landing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseKind {
    /// Something new the user can do, or a visible change to what they
    /// could do
    Feature,
    /// Something that was broken works now
    Fix,
    /// The same behavior, faster or lighter
    Perf,
    /// Code reorganized with no change the user sees
    Refactor,
    /// Documentation only
    Docs,
    /// Tests only
    Tests,
    /// Build, CI, dependencies, releases and other upkeep
    Chore,
}

impl ReleaseKind {
    /// Every kind, in the order the Features page lists its filters.
    pub const ALL: [Self; 7] = [
        Self::Feature,
        Self::Fix,
        Self::Perf,
        Self::Refactor,
        Self::Docs,
        Self::Tests,
        Self::Chore,
    ];

    /// The kind's name, as stored and shown: `feature`, `fix`, ...
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Feature => "feature",
            Self::Fix => "fix",
            Self::Perf => "perf",
            Self::Refactor => "refactor",
            Self::Docs => "docs",
            Self::Tests => "tests",
            Self::Chore => "chore",
        }
    }
}

impl fmt::Display for ReleaseKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// A text that names no [`ReleaseKind`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a release kind: {0:?}")]
pub struct UnknownKind(pub String);

impl FromStr for ReleaseKind {
    type Err = UnknownKind;

    /// A kind's label in any case, or a common other name for it
    /// (`feat`, `bugfix`, `performance`, `test`, `doc`, `build`, `ci`).
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let kind = match text.trim().to_ascii_lowercase().as_str() {
            "feature" | "feat" | "features" => Self::Feature,
            "fix" | "bugfix" | "bug" | "bug fix" | "fixes" => Self::Fix,
            "perf" | "performance" => Self::Perf,
            "refactor" | "refactoring" => Self::Refactor,
            "docs" | "doc" | "documentation" => Self::Docs,
            "tests" | "test" | "testing" => Self::Tests,
            "chore" | "build" | "ci" | "deps" | "release" => Self::Chore,
            _ => return Err(UnknownKind(text.to_string())),
        };
        Ok(kind)
    }
}

/// Who wrote a record's kind, title and summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Classification {
    /// A model read the change and wrote them
    Llm {
        /// The model that answered
        model: String,
        /// When it answered
        at_ms: u64,
    },
    /// They were made without a model, from the changelog fragment or
    /// the commit, because the model was not asked yet, failed or gave
    /// an unusable answer
    Fallback {
        /// Why, in a few words (`model timed out`, `backfill`)
        reason: String,
    },
}

/// When a fallback record is asked about again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reclassify {
    /// Model calls made for it so far
    pub attempts: u32,
    /// When the next is due
    pub due_ms: u64,
}

/// One change that landed on a repo's target branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRecord {
    /// The commit that brought it onto the target: the record's key
    pub merge_commit: String,
    /// When it landed
    pub landed_ms: u64,
    /// The repo it landed in (its `origin` key, else its folder)
    pub repo: String,
    /// The branch it landed on (`main`)
    pub target: String,
    /// What kind of change it is
    pub kind: ReleaseKind,
    /// A short title a user can read
    pub title: String,
    /// One or two sentences for the user on what changed
    pub summary: String,
    /// The app or area it touches (`chat`, `merge queue`, `desktop`)
    pub area: String,
    /// The PR it landed through, when there was one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
    /// The branch that was merged, when known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The code of the agent that wrote it (`RUS554`), when known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The merge queue's entry (`q1238`), when it landed through the queue
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Who wrote its kind, title and summary
    pub classified: Classification,
    /// Set while a model should still be asked about it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reclassify: Option<Reclassify>,
}

impl ReleaseRecord {
    /// Where a page that ends with this record continues.
    #[must_use]
    pub fn cursor(&self) -> FeedCursor {
        FeedCursor {
            landed_ms: self.landed_ms,
            merge_commit: self.merge_commit.clone(),
        }
    }

    /// Whether a model wrote it.
    #[must_use]
    pub const fn is_classified(&self) -> bool {
        matches!(self.classified, Classification::Llm { .. })
    }
}

/// A place in the feed: records older than it come after it. Records are
/// ordered by when they landed, then by merge commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedCursor {
    /// When the last record shown landed
    pub landed_ms: u64,
    /// Its merge commit
    pub merge_commit: String,
}

/// Records a page holds when the query names no limit.
pub const DEFAULT_PAGE: u32 = 50;
/// Most records one page holds.
pub const MAX_PAGE: u32 = 200;

/// A page of the feed the UI asks for: newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFeedQuery {
    /// Only records of this kind; every kind when `None`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ReleaseKind>,
    /// Only records older than this; from the newest when `None`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<FeedCursor>,
    /// Most records to return, at most [`MAX_PAGE`]
    #[serde(default = "default_page")]
    pub limit: u32,
}

const fn default_page() -> u32 {
    DEFAULT_PAGE
}

impl Default for ReleaseFeedQuery {
    fn default() -> Self {
        Self {
            kind: None,
            before: None,
            limit: DEFAULT_PAGE,
        }
    }
}

impl ReleaseFeedQuery {
    /// The first page of records of `kind`, or of every kind.
    #[must_use]
    pub fn newest(kind: Option<ReleaseKind>) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    /// How many records the page holds: `limit`, between 1 and
    /// [`MAX_PAGE`].
    #[must_use]
    pub fn page_len(&self) -> usize {
        self.limit.clamp(1, MAX_PAGE) as usize
    }
}

/// The records a [`ReleaseFeedQuery`] asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFeedPage {
    /// Newest first
    pub records: Vec<ReleaseRecord>,
    /// Where the next page starts; `None` when this one holds the oldest
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<FeedCursor>,
}

#[cfg(test)]
mod tests;
