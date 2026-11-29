//! [`ShadowSync::verify_agent`]: the checker that compares the copy in
//! Postgres with the local record, entry by entry, down to the bytes.

use crate::sync::{ShadowSync, BATCH, BATCH_ROWS};
use crate::ShadowError;
use aura_core_types::{AgentId, RecordEntry};
use aura_db::{head, scan, AgentKey, TenantTx};
use aura_store_record::ReadStore;

/// What [`ShadowSync::verify_agent`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verification {
    pub local_head: u64,
    pub remote_head: u64,
    /// How many entries both have and agree on
    pub matching: u64,
    /// The first entry they disagree on (hash, or body once opened), if
    /// any
    pub first_mismatch: Option<u64>,
}

impl Verification {
    /// Whether Postgres holds exactly the local record.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.first_mismatch.is_none() && self.local_head == self.remote_head
    }
}

impl ShadowSync {
    /// Compare `agent`'s record in Postgres with the local one: every
    /// entry both have must have the same seq and hash, and its body,
    /// opened, must decode to the very entry the local store holds.
    ///
    /// # Errors
    /// When either side can't be read.
    pub async fn verify_agent(&self, agent: AgentId) -> Result<Verification, ShadowError> {
        let local_head = self
            .blocking(move |store| store.get_head_seq(agent))
            .await?;
        let key = AgentKey(*agent.as_bytes());
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        let remote_head = head(&mut tx, key).await?.seq;
        let mut found = Verification {
            local_head,
            remote_head,
            matching: 0,
            first_mismatch: None,
        };
        let mut next = 1;
        while next <= local_head.min(remote_head) {
            let remote = scan(&mut tx, key, next, BATCH_ROWS).await?;
            let from = next;
            let local = self
                .blocking(move |store| store.scan_record(agent, from, BATCH))
                .await?;
            for (theirs, ours) in remote.iter().zip(&local) {
                if theirs.seq != ours.seq || !self.same(theirs, ours) {
                    found.first_mismatch = Some(ours.seq.min(theirs.seq));
                    return Ok(found);
                }
                found.matching += 1;
                next = ours.seq + 1;
            }
            if remote.is_empty() || local.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// Whether row `theirs` is entry `ours`: the same hash, and a body
    /// that opens and decodes to it.
    fn same(&self, theirs: &aura_db::RecordRow, ours: &RecordEntry) -> bool {
        if theirs.tx_hash != ours.tx.hash.as_bytes() {
            return false;
        }
        let Ok(plain) = self.cipher.open(&theirs.body) else {
            return false;
        };
        serde_json::from_slice::<RecordEntry>(&plain).is_ok_and(|entry| &entry == ours)
    }
}
