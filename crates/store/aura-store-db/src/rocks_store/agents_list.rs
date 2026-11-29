//! Listing the agents that have a record, for whatever copies records
//! somewhere else (the Postgres shadow sync).

use super::RocksStore;
use crate::cf;
use crate::error::{backend, StoreError};
use crate::keys::{AgentMetaKey, KeyCodec, MetaField};
use aura_core_types::AgentId;
use rocksdb::IteratorMode;

impl RocksStore {
    /// Every agent with a head in this store, in key order. Reads the
    /// metadata column family's keys only, so it is cheap even for a
    /// store with long records.
    ///
    /// # Errors
    /// When the store can't be read.
    pub fn agents_with_records(&self) -> Result<Vec<AgentId>, StoreError> {
        let cf_meta = self.cf(cf::AGENT_META)?;
        let mut agents = Vec::new();
        for row in self.db.iterator_cf(&cf_meta, IteratorMode::Start) {
            let (key, _) = row.map_err(backend)?;
            // Other key shapes in the family are not agent heads.
            let Ok(meta) = AgentMetaKey::decode(&key) else {
                continue;
            };
            if meta.field == MetaField::HeadSeq {
                agents.push(meta.agent_id);
            }
        }
        Ok(agents)
    }
}
