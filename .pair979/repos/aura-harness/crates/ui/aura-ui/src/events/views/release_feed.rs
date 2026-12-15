//! What the UI and the session say about the release feed, the Dev app's
//! Features page: one type each way, carried by `UiEvent::ReleaseFeed`
//! and `UiCommand::ReleaseFeed`. See `docs/release-feed.md`.

use aura_core_types::release_feed::{ReleaseFeedPage, ReleaseFeedQuery, ReleaseRecord};
use serde::{Deserialize, Serialize};

/// A request of the UI about the release feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseFeedRequest {
    /// The records the query asks for, newest first: answered by
    /// [`ReleaseFeedUpdate::Page`], or [`ReleaseFeedUpdate::Failed`]
    Page(ReleaseFeedQuery),
}

/// The session's word to the UI about the release feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseFeedUpdate {
    /// The page `query` asked for
    Page {
        /// The query, as asked, so the UI can tell which page this is
        query: ReleaseFeedQuery,
        /// Its records
        page: ReleaseFeedPage,
    },
    /// Live: a record was stored or changed (a landing classified, or a
    /// fallback reclassified). An open page puts it in its place by
    /// `(landed_ms, merge_commit)`, or replaces the one of its commit.
    Changed(Box<ReleaseRecord>),
    /// The page `query` asked for could not be read
    Failed {
        /// The query, as asked
        query: ReleaseFeedQuery,
        /// Why, for the user
        message: String,
    },
}
