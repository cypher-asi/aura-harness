//! The release feed in the shared agent-state `RocksDB`: one classified
//! [`ReleaseRecord`] per change that landed on a repo's target, read by
//! the Dev app's Features page newest first (`docs/release-feed.md`).
//!
//! # Key formats
//!
//! All rows are in the `release_feed` CF:
//!
//! * `c/{sha}`: the record of merge commit `sha`, sealed JSON.
//! * `t/{landed_ms:020}/{sha}`: every record by when it landed.
//! * `k/{kind}/{landed_ms:020}/{sha}`: each kind's records by when they
//!   landed.
//! * `p/{due_ms:020}/{sha}`: records a model should be asked about again
//!   ([`ReleaseRecord::reclassify`]), by when.
//!
//! Index rows have empty values; their keys hold only the time, the kind
//! and the commit, which say nothing a record's sealed value doesn't.
//!
//! # Invariants
//!
//! * A record and its index rows change in one `WriteBatch` under the
//!   store's write lock, so an index row always names a stored record and
//!   a record has exactly the index rows of its current kind, time and
//!   due time: [`ReleaseFeedStore::upsert`] deletes the old ones in the
//!   batch that writes the new.
//! * The merge commit is the key: [`ReleaseFeedStore::insert_new`] never
//!   replaces a record, so landing the same commit twice stores it once.
//! * A merge commit is 4 to 64 hex digits, so a key can't reach outside
//!   its prefix.
//! * Pages are newest first, ordered by `(landed_ms, sha)`; a cursor is
//!   exclusive, so pages neither repeat nor skip a record.
//!
//! # Failure modes
//!
//! * A value that fails to unseal or decode fails the read (fail closed).
//!
//! Every method is synchronous and blocking; async callers run them on
//! `spawn_blocking`.

mod keys;
mod read;
mod store;

pub use aura_core_types::release_feed::{
    Classification, FeedCursor, Reclassify, ReleaseFeedPage, ReleaseFeedQuery, ReleaseKind,
    ReleaseRecord,
};
pub use store::ReleaseFeedStore;

use crate::seal::SealError;

/// Why a release feed call failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReleaseFeedError {
    /// The database was opened without the `release_feed` family.
    #[error("missing column family {0}")]
    MissingColumnFamily(&'static str),
    /// `RocksDB` failed.
    #[error("{context}: {source}")]
    Rocks {
        context: String,
        #[source]
        source: rocksdb::Error,
    },
    /// A value could not be encoded or decoded.
    #[error("{context}: {source}")]
    Serde {
        context: String,
        #[source]
        source: serde_json::Error,
    },
    /// A value could not be sealed or opened.
    #[error("{context}: {source}")]
    Seal {
        context: String,
        #[source]
        source: SealError,
    },
    /// A merge commit that isn't 4 to 64 hex digits.
    #[error("not a commit id: {0:?}")]
    InvalidCommit(String),
}

#[cfg(test)]
mod tests;
