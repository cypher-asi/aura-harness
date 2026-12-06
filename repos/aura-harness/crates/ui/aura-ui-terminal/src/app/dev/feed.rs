//! The release feed as the UI holds it: the records of the pages read so
//! far, newest first, what was asked and not answered yet, and how each
//! record reads on the page.
//!
//! # Invariants
//!
//! * `records` is newest first by `(landed_ms, merge_commit)`, with one
//!   record per merge commit, whatever order pages and live changes come
//!   in.
//! * Only the answer to the query in flight (`pending`) is taken; an
//!   answer to an older one is dropped.
//! * A live record older than the last one loaded, while older pages are
//!   left to read, is dropped: its page brings it in its place.

use crate::components::release_feed::{FeedEntry, FeedMore, Tag, TagTone};
use aura_core_types::release_feed::{
    FeedCursor, ReleaseFeedPage, ReleaseFeedQuery, ReleaseKind, ReleaseRecord,
};
use aura_ui::events::ReleaseFeedUpdate;
use std::cmp::Ordering;

/// Where the first page is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum FeedStatus {
    /// Not asked for yet
    #[default]
    Idle,
    /// Asked for, not answered
    Loading,
    /// Read: `records` holds it and every page after it read so far
    Loaded,
    /// It could not be read: why
    Failed(String),
}

/// The release feed the UI holds.
#[derive(Debug, Default)]
pub(crate) struct ReleaseFeedState {
    pub(crate) status: FeedStatus,
    /// Newest first
    pub(crate) records: Vec<ReleaseRecord>,
    /// Where the next page starts; `None` once the oldest is read
    pub(crate) next: Option<FeedCursor>,
    /// The query asked and not answered yet
    pub(crate) pending: Option<ReleaseFeedQuery>,
    /// Why the last older page could not be read
    pub(crate) more_failed: Option<String>,
}

impl ReleaseFeedState {
    /// The first page's query, to ask when the page comes to the front:
    /// only when it was not asked yet, or failed.
    pub(crate) fn open(&mut self) -> Option<ReleaseFeedQuery> {
        match self.status {
            FeedStatus::Idle | FeedStatus::Failed(_) => Some(self.reload()),
            FeedStatus::Loading | FeedStatus::Loaded => None,
        }
    }

    /// The first page's query, asked again whatever was read.
    pub(crate) fn reload(&mut self) -> ReleaseFeedQuery {
        let query = ReleaseFeedQuery::newest(None);
        if self.status != FeedStatus::Loaded {
            self.status = FeedStatus::Loading;
        }
        self.more_failed = None;
        self.pending = Some(query.clone());
        query
    }

    /// The next older page's query, when there is one to read and
    /// nothing is in flight.
    pub(crate) fn more(&mut self) -> Option<ReleaseFeedQuery> {
        if self.status != FeedStatus::Loaded || self.pending.is_some() {
            return None;
        }
        let query = ReleaseFeedQuery {
            before: Some(self.next.clone()?),
            ..ReleaseFeedQuery::default()
        };
        self.more_failed = None;
        self.pending = Some(query.clone());
        Some(query)
    }

    /// Take what the session said.
    pub(crate) fn apply(&mut self, update: ReleaseFeedUpdate) {
        match update {
            ReleaseFeedUpdate::Page { query, page } => self.page(&query, page),
            ReleaseFeedUpdate::Changed(record) => self.changed(*record),
            ReleaseFeedUpdate::Failed { query, message } => self.failed(&query, message),
        }
    }

    fn page(&mut self, query: &ReleaseFeedQuery, page: ReleaseFeedPage) {
        if self.pending.as_ref() != Some(query) {
            return;
        }
        self.pending = None;
        if query.before.is_none() {
            self.records.clear();
        }
        for record in page.records {
            self.place(record);
        }
        self.next = page.next;
        self.status = FeedStatus::Loaded;
    }

    /// A record stored or changed, live: in its place, or dropped when
    /// its page is still to be read.
    fn changed(&mut self, record: ReleaseRecord) {
        if self.status != FeedStatus::Loaded {
            // The first page, when it comes, is read after it.
            return;
        }
        let older_than_loaded = self
            .records
            .last()
            .is_some_and(|last| newest_first(&record, last) == Ordering::Greater);
        if self.next.is_some() && older_than_loaded {
            self.records
                .retain(|r| r.merge_commit != record.merge_commit);
            return;
        }
        self.place(record);
    }

    fn failed(&mut self, query: &ReleaseFeedQuery, message: String) {
        if self.pending.as_ref() != Some(query) {
            return;
        }
        self.pending = None;
        if query.before.is_some() {
            self.more_failed = Some(message);
        } else if self.status != FeedStatus::Loaded {
            self.status = FeedStatus::Failed(message);
        } else {
            // A reload failed: keep what is shown, and say so under it.
            self.more_failed = Some(message);
        }
    }

    /// Put `record` in its place, newest first, instead of the record of
    /// its commit.
    fn place(&mut self, record: ReleaseRecord) {
        self.records
            .retain(|r| r.merge_commit != record.merge_commit);
        let at = self
            .records
            .partition_point(|r| newest_first(r, &record) == Ordering::Less);
        self.records.insert(at, record);
    }

    /// What the line under the entries says.
    pub(crate) fn more_line(&self) -> FeedMore {
        if let Some(why) = &self.more_failed {
            return FeedMore::Failed(format!("{why} · press r to try again"));
        }
        match &self.pending {
            Some(query) if query.before.is_some() => FeedMore::Loading,
            _ => FeedMore::Nothing,
        }
    }
}

/// `a` against `b` in the feed's order: newest first, by when it landed,
/// then by merge commit.
fn newest_first(a: &ReleaseRecord, b: &ReleaseRecord) -> Ordering {
    (b.landed_ms, &b.merge_commit).cmp(&(a.landed_ms, &a.merge_commit))
}

/// The tag `kind` shows: its label and tone. A fix reads `bug fix`.
pub(crate) const fn kind_tag(kind: ReleaseKind) -> Tag {
    let (label, tone) = match kind {
        ReleaseKind::Feature => ("feature", TagTone::Accent),
        ReleaseKind::Fix => ("bug fix", TagTone::Error),
        ReleaseKind::Perf => ("perf", TagTone::Warning),
        ReleaseKind::Refactor => ("refactor", TagTone::Muted),
        ReleaseKind::Docs => ("docs", TagTone::Muted),
        ReleaseKind::Tests => ("tests", TagTone::Muted),
        ReleaseKind::Chore => ("chore", TagTone::Muted),
    };
    Tag { label, tone }
}

/// Characters of a merge commit shown.
const SHORT_COMMIT: usize = 7;

/// When `ms` landed, as the page shows it: `Jun 15, 2025`, in UTC, the
/// year always shown.
pub(crate) fn landed_date(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map_or_else(String::new, |at| at.format("%b %-d, %Y").to_string())
}

/// `record` as the page shows it.
pub(crate) fn feed_entry(record: &ReleaseRecord) -> FeedEntry {
    let short: String = record.merge_commit.chars().take(SHORT_COMMIT).collect();
    let mut meta: Vec<String> = Vec::with_capacity(3);
    if let Some(pr) = record.pr {
        meta.push(format!("PR #{pr}"));
    }
    meta.push(short);
    if !record.area.trim().is_empty() {
        meta.push(record.area.trim().to_string());
    }
    FeedEntry {
        tag: kind_tag(record.kind),
        title: record.title.clone(),
        summary: record.summary.clone(),
        date: landed_date(record.landed_ms),
        meta: meta.join(" · "),
    }
}
