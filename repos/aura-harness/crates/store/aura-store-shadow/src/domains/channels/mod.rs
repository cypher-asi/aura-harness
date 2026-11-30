//! [`Channels`]: the channels, their members and their posts
//! (`channels`, `channel_members`, `channel_posts`), the store section 7.1
//! copies after the agent settings and memories.
//!
//! # Rows
//!
//! Each row of the three column families, keyed as stored and its body
//! the opened value as stored (the key formats are `aura_store_db`'s
//! `channels` module docs):
//!
//! - `channels`: `c/{id}` channel records, `s/{slug}` slugs,
//!   `p/{channel}/{project}` legacy project links, `l/{id}` seen marks
//!   and `h/{key}` post summaries.
//! - `channel_members`: `m/{channel}/` + agent id member records and the
//!   `a/` + agent id reverse index.
//! - `channel_posts`: `{channel}/{at_ms:020}/{seq:010}`, so key order is
//!   post order. Posts are only ever appended, so a pass after the first
//!   sends just the new ones, though it lists them all.
//!
//! Nothing is decoded: a row the app can't read is copied too, since the
//! copy is the import.
//!
//! # Assumptions and failure modes
//!
//! The families are read one after another as they stand, without a
//! snapshot (`RocksStore::family_values`), so the listing works on the
//! secondary `aura db verify` opens. A write landing between two families'
//! reads (a member added with its channel) is caught by the next pass; the
//! copy is behind in the meantime, which verifies clean. A family that
//! can't be read or a value that doesn't open fails the listing, so the
//! pass fails and nothing of the copy is deleted. Nothing here writes
//! locally.

use super::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Which column family goes in which table, in table order.
const FAMILIES: [(&str, Table); 3] = [
    (cf::CHANNELS, Table::Channels),
    (cf::CHANNEL_MEMBERS, Table::ChannelMembers),
    (cf::CHANNEL_POSTS, Table::ChannelPosts),
];

/// The tables of [`Channels`].
const TABLES: &[Table] = &[Table::Channels, Table::ChannelMembers, Table::ChannelPosts];

/// The channels of one local store.
pub struct Channels {
    store: Arc<RocksStore>,
}

impl Channels {
    /// The channels of `store`, as the app opens it or as a secondary.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>) -> Self {
        Self { store }
    }
}

impl Domain for Channels {
    fn name(&self) -> &'static str {
        "channels"
    }

    fn tables(&self) -> &'static [Table] {
        TABLES
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for (family, table) in FAMILIES {
            let values = self
                .store
                .family_values(family)
                .map_err(|e| format!("reading {family}: {e}"))?;
            rows.extend(
                values
                    .into_iter()
                    .map(|(key, plain)| LocalRow { table, key, plain }),
            );
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
