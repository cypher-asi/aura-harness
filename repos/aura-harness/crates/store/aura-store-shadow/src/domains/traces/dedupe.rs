//! Dedupe (D6): a trace's record rows are projections of kernel record
//! entries, which the record's copy already holds (`record_entries`,
//! keyed `(org_id, agent_id, seq)`). A row that is exactly what its
//! entry derives to is listed as a reference to that entry instead of a
//! copy: `{"record_ref":{"agent_id":"<hex>","seq":n}}`.
//!
//! # Invariants
//!
//! - Nothing is lost: a row is a reference only when deriving it from the
//!   local entry gives its bytes exactly; any other row (no `seq`, no
//!   entry, other bytes) is listed in full.
//! - The cache changes no decision: it keeps references only (record
//!   entries never change once committed, so a reference stays right),
//!   each with the bytes it was made for, and a hit needs equal bytes.

use aura_core_types::{AgentId, RecordEntry};
use aura_store_db::{ReadStore as _, RocksStore, StoreError};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// How a record row derives from its entry: the bytes `TraceStore` keeps
/// for it (`aura-agent-trace`'s `RecordRow::from_entry`, as JSON), or
/// `None` when it can't be encoded. Passed in where the domain is
/// registered, since the derivation lives above the store layer.
pub type RecordRowOf = fn(&RecordEntry) -> Option<Vec<u8>>;

/// The record rows of one store, deduped against its record.
pub(super) struct Dedupe {
    record_row: RecordRowOf,
    /// References made by the last listing, by step key
    refs: Mutex<HashMap<Vec<u8>, Reference>>,
}

/// A reference and the row bytes it stands for.
#[derive(Debug, Clone)]
struct Reference {
    plain: Vec<u8>,
    body: Vec<u8>,
}

/// One listing's dedupe: the references it reuses and those it makes.
pub(super) struct Pass<'a> {
    dedupe: &'a Dedupe,
    store: &'a RocksStore,
    last: HashMap<Vec<u8>, Reference>,
    next: HashMap<Vec<u8>, Reference>,
}

impl Dedupe {
    pub(super) fn new(record_row: RecordRowOf) -> Self {
        Self {
            record_row,
            refs: Mutex::new(HashMap::new()),
        }
    }

    /// Start a listing of `store`'s rows.
    pub(super) fn pass<'a>(&'a self, store: &'a RocksStore) -> Pass<'a> {
        let last = std::mem::take(&mut *self.refs.lock().unwrap_or_else(PoisonError::into_inner));
        Pass {
            dedupe: self,
            store,
            last,
            next: HashMap::new(),
        }
    }
}

impl Pass<'_> {
    /// What to list for the record row `plain` under `key`, of a run
    /// owned by `owners`: a reference to its entry, else the row.
    ///
    /// # Errors
    /// The local record couldn't be read (other than a missing entry).
    pub(super) fn listed(
        &mut self,
        key: &[u8],
        plain: Vec<u8>,
        owners: &[AgentId],
    ) -> Result<Vec<u8>, String> {
        if let Some(cached) = self.last.remove(key).filter(|cached| cached.plain == plain) {
            let body = cached.body.clone();
            self.next.insert(key.to_vec(), cached);
            return Ok(body);
        }
        match self.reference(&plain, owners)? {
            Some(body) => {
                self.next.insert(
                    key.to_vec(),
                    Reference {
                        plain,
                        body: body.clone(),
                    },
                );
                Ok(body)
            }
            None => Ok(plain),
        }
    }

    /// Keep this listing's references for the next one: only the rows
    /// still listed, so the cache never outgrows the store.
    pub(super) fn finish(self) {
        *self
            .dedupe
            .refs
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = self.next;
    }

    /// The reference body for `plain` if an owner's entry derives to it.
    fn reference(&self, plain: &[u8], owners: &[AgentId]) -> Result<Option<Vec<u8>>, String> {
        let Some(seq) = seq_of(plain) else {
            return Ok(None);
        };
        for &agent in owners {
            let entry = match self.store.get_record_entry(agent, seq) {
                Ok(entry) => entry,
                Err(StoreError::RecordEntryNotFound(..)) => continue,
                Err(e) => return Err(format!("reading record entry {seq} of {agent}: {e}")),
            };
            if (self.dedupe.record_row)(&entry).as_deref() == Some(plain) {
                return Ok(Some(reference_body(agent, seq)));
            }
        }
        Ok(None)
    }
}

/// The record seq a record row names.
fn seq_of(plain: &[u8]) -> Option<u64> {
    let row: serde_json::Value = serde_json::from_slice(plain).ok()?;
    row.get("seq")?.as_u64()
}

/// The body that stands for entry `seq` of `agent`.
pub(super) fn reference_body(agent: AgentId, seq: u64) -> Vec<u8> {
    let reference = serde_json::json!({
        "record_ref": { "agent_id": agent.to_hex(), "seq": seq }
    });
    reference.to_string().into_bytes()
}
