//! [`ReleaseFeed`]: the release feed's records (`release_feed`,
//! `docs/release-feed.md`), one classified record per change that landed
//! on a repo's target. Postgres keeps them as a backup only (D6 there):
//! the app reads the feed from the local store.
//!
//! # Rows
//!
//! One row per record, keyed as stored (`c/{sha}`, the merge commit), its
//! body the opened record, JSON. A record is keyed by its merge commit, so
//! a pass that runs again sends nothing new, and a record the classifier
//! rewrites (a model's answer replacing the fallback) replaces its one row.
//!
//! The family's index rows (`t/`, `k/`, `p/`) are not copied: each is
//! derived from a record's time, kind and due time, so the records rebuild
//! them, and their values are empty and never sealed, so they are skipped
//! before they are read.
//!
//! # Assumptions and failure modes
//!
//! The family is read as it stands (`RocksStore::family_values_where`), so
//! the listing works on the secondary `aura db verify` opens. A family that
//! can't be read or a record that doesn't open fails the listing, so the
//! pass fails and nothing of the copy is deleted. Nothing here writes
//! locally.

use crate::domains::{Domain, LocalRow};
use crate::domains::{Opening, Store};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Each record of the release feed, keyed by its merge commit.
pub const RELEASE_FEED: Table = Table::new(42, "release_feed");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "release-feed",
    tables: &[RELEASE_FEED],
    open,
};

/// What a record row's key starts with (`aura_store_db::release_feed`'s
/// key formats); every other row of the family is an index.
const RECORD_PREFIX: &[u8] = b"c/";

fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(ReleaseFeed::new(Arc::clone(at.store)))
}

/// The release feed of one local store.
pub struct ReleaseFeed {
    store: Arc<RocksStore>,
}

impl ReleaseFeed {
    /// The release feed of `store`, as the app opens it or as a secondary.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>) -> Self {
        Self { store }
    }
}

impl Domain for ReleaseFeed {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let family = cf::RELEASE_FEED;
        let values = self
            .store
            .family_values_where(family, |key| key.starts_with(RECORD_PREFIX))
            .map_err(|e| format!("reading {family}: {e}"))?;
        Ok(values
            .into_iter()
            .map(|(key, plain)| LocalRow {
                table: RELEASE_FEED,
                key,
                plain,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests;
