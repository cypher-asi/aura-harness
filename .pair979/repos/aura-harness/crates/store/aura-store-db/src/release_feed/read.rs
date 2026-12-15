//! Reads: pages of the feed, records due for a model, and the count.

use super::keys;
use super::store::{rocks, ReleaseFeedStore, Result};
use super::{ReleaseFeedPage, ReleaseFeedQuery, ReleaseRecord};
use rocksdb::{Direction, IteratorMode};

impl ReleaseFeedStore {
    /// The page `query` asks for: records newest first, of its kind when
    /// it names one, older than its cursor when it has one.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn page(&self, query: &ReleaseFeedQuery) -> Result<ReleaseFeedPage> {
        let prefix = match query.kind {
            Some(kind) => keys::kind_prefix(kind),
            None => keys::TIME_PREFIX.to_vec(),
        };
        let start = match &query.before {
            Some(cursor) => {
                let at = format!("{:020}/{}", cursor.landed_ms, cursor.merge_commit);
                [prefix.as_slice(), at.as_bytes()].concat()
            }
            None => [prefix.as_slice(), b"~"].concat(),
        };
        let wanted = query.page_len();
        let family = self.cf()?;
        let mut records = Vec::with_capacity(wanted);
        let mut more = false;
        let mode = IteratorMode::From(&start, Direction::Reverse);
        for item in self.db.iterator_cf(&family, mode) {
            let (key, _) = item.map_err(|source| rocks("scanning the release feed", source))?;
            if !key.starts_with(&prefix) {
                break;
            }
            // Reverse from `start` begins at `start` itself when it is a
            // key: the cursor's own record, shown on the page before.
            if *key == *start {
                continue;
            }
            if records.len() == wanted {
                more = true;
                break;
            }
            if let Some(record) = self.indexed(&key)? {
                records.push(record);
            }
        }
        let next = if more {
            records.last().map(ReleaseRecord::cursor)
        } else {
            None
        };
        Ok(ReleaseFeedPage { records, next })
    }

    /// Up to `limit` records a model should be asked about again by
    /// `now_ms`, the longest due first.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn due(&self, now_ms: u64, limit: usize) -> Result<Vec<ReleaseRecord>> {
        let end = keys::due_after(now_ms);
        let family = self.cf()?;
        let mut records = Vec::new();
        let mode = IteratorMode::From(keys::DUE_PREFIX, Direction::Forward);
        for item in self.db.iterator_cf(&family, mode) {
            let (key, _) = item.map_err(|source| rocks("scanning due records", source))?;
            if !key.starts_with(keys::DUE_PREFIX) || *key >= *end || records.len() >= limit {
                break;
            }
            if let Some(record) = self.indexed(&key)? {
                records.push(record);
            }
        }
        Ok(records)
    }

    /// How many records the feed holds.
    ///
    /// # Errors
    /// Store failures.
    pub fn len(&self) -> Result<usize> {
        let family = self.cf()?;
        let mut count = 0;
        let mode = IteratorMode::From(keys::RECORD_PREFIX, Direction::Forward);
        for item in self.db.iterator_cf(&family, mode) {
            let (key, _) = item.map_err(|source| rocks("counting the release feed", source))?;
            if !key.starts_with(keys::RECORD_PREFIX) {
                break;
            }
            count += 1;
        }
        Ok(count)
    }

    /// Whether the feed holds no record.
    ///
    /// # Errors
    /// Store failures.
    pub fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }

    /// The record an index row names. Index rows and records change
    /// together, so a row naming none is never written; `None` skips one
    /// rather than failing the page.
    fn indexed(&self, key: &[u8]) -> Result<Option<ReleaseRecord>> {
        match keys::commit_of(key) {
            Some(sha) => self.get(sha),
            None => Ok(None),
        }
    }
}
