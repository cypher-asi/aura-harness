//! The audit log: one [`AuditEvent`] per change, use, reveal or refusal,
//! keyed by a big-endian `u64` sequence number. No event holds a value,
//! nor anything derived from one beyond the 8-character fingerprint.
//!
//! `use` events are merged: one row per entry, principal and minute,
//! with a count, so an agent polling a job doesn't flood the log. Rows
//! older than [`AUDIT_RETENTION_MS`] are pruned.
//!
//! Every method here runs under the vault's write lock: an event is
//! staged into the batch that makes the change, and only once that
//! batch is written does [`AuditLog::committed`] advance the sequence,
//! so a failed write leaves no gap and no merged count behind. A batch
//! holds at most one event.

use crate::error::VaultError;
use crate::name::EntryName;
use crate::policy::{DenyReason, Principal};
use crate::rows::{Batch, Family, Rows};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use zeroize::Zeroizing;

/// How long audit rows are kept: 90 days.
pub const AUDIT_RETENTION_MS: u64 = 90 * 24 * 60 * 60 * 1000;

/// `use` events within one minute merge into one row.
const MINUTE_MS: u64 = 60 * 1000;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    /// An entry was created.
    Create,
    /// An entry's label, policy, delivery or expiry changed.
    Update,
    /// An entry's value was replaced.
    Rotate,
    /// An entry was deleted.
    Delete,
    /// An integration used an entry.
    Use,
    /// The user copied an entry's value.
    Reveal,
    /// An entry was delivered to a cloud machine.
    Deliver,
    /// An entry was taken back from cloud machines.
    Undeliver,
    /// Something was refused.
    Deny,
    /// The vault key was replaced.
    Rekey,
}

/// One audit row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    /// Its sequence number, increasing
    pub seq: u64,
    /// When it happened (a merged `use`: its first use that minute)
    pub ms: u64,
    /// What happened
    pub action: AuditAction,
    /// The entry, if it was about one
    #[serde(default)]
    pub name: Option<EntryName>,
    /// Who did it
    pub principal: Principal,
    /// The value's fingerprint, after the change
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// The value's fingerprint before a rotation
    #[serde(default)]
    pub previous_fingerprint: Option<String>,
    /// Why a `deny` was refused
    #[serde(default)]
    pub reason: Option<DenyReason>,
    /// How many times it happened: more than 1 for merged uses
    pub count: u32,
}

impl AuditEvent {
    /// A new event; the log gives it its sequence number.
    pub(crate) fn new(
        action: AuditAction,
        name: Option<&EntryName>,
        principal: &Principal,
        ms: u64,
    ) -> Self {
        Self {
            seq: 0,
            ms,
            action,
            name: name.cloned(),
            principal: principal.clone(),
            fingerprint: None,
            previous_fingerprint: None,
            reason: None,
            count: 1,
        }
    }

    pub(crate) fn fingerprint(mut self, fingerprint: &str) -> Self {
        self.fingerprint = Some(fingerprint.to_string());
        self
    }
}

/// Which events to read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditFilter {
    /// Only this entry's
    pub name: Option<EntryName>,
    /// At most this many, newest first
    pub limit: Option<usize>,
}

/// Where the next event goes, and the `use` rows still open this minute.
struct State {
    next_seq: u64,
    uses: HashMap<(EntryName, Principal), AuditEvent>,
}

/// The log's in-memory state over the `vault_audit` family.
pub(crate) struct AuditLog {
    state: Mutex<State>,
}

fn key(seq: u64) -> Vec<u8> {
    seq.to_be_bytes().to_vec()
}

fn encode(event: &AuditEvent) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    serde_json::to_vec(event)
        .map(Zeroizing::new)
        .map_err(|e| VaultError::corrupt(format!("audit {}", event.seq), &e))
}

fn decode(key: &[u8], bytes: &[u8]) -> Result<AuditEvent, VaultError> {
    serde_json::from_slice(bytes).map_err(|e| VaultError::corrupt(format!("audit {key:?}"), &e))
}

impl AuditLog {
    /// The log of `rows`, continuing after its last event.
    pub(crate) fn open(rows: &dyn Rows) -> Result<Self, VaultError> {
        let next_seq = match rows.last_key(Family::Audit)? {
            Some(last) => {
                let bytes: [u8; 8] =
                    last.as_slice()
                        .try_into()
                        .map_err(|_| VaultError::Corrupt {
                            row: "audit".to_string(),
                            detail: "a key isn't 8 bytes".to_string(),
                        })?;
                u64::from_be_bytes(bytes) + 1
            }
            None => 1,
        };
        let log = Self::fresh();
        log.lock().next_seq = next_seq;
        Ok(log)
    }

    /// The log of a vault with no rows yet.
    pub(crate) fn fresh() -> Self {
        Self {
            state: Mutex::new(State {
                next_seq: 1,
                uses: HashMap::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Changed only after a write succeeds, in one step; consistent
        // after a poisoning panic.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stage `event` as the next row; returns it numbered.
    pub(crate) fn stage(
        &self,
        batch: &mut Batch,
        mut event: AuditEvent,
    ) -> Result<AuditEvent, VaultError> {
        event.seq = self.lock().next_seq;
        batch.put(Family::Audit, key(event.seq), encode(&event)?);
        Ok(event)
    }

    /// Stage a use of `name` by `principal` at `now_ms`: the row of
    /// this minute counted up, or a new row. Also says whether it opens
    /// a new minute (when the entry's last use is worth recording).
    pub(crate) fn stage_use(
        &self,
        batch: &mut Batch,
        name: &EntryName,
        principal: &Principal,
        now_ms: u64,
    ) -> Result<(AuditEvent, bool), VaultError> {
        let open = self
            .lock()
            .uses
            .get(&(name.clone(), principal.clone()))
            .filter(|event| event.ms / MINUTE_MS == now_ms / MINUTE_MS)
            .cloned();
        let (event, new_minute) = match open {
            Some(mut event) => {
                event.count = event.count.saturating_add(1);
                batch.put(Family::Audit, key(event.seq), encode(&event)?);
                (event, false)
            }
            None => {
                let event = AuditEvent::new(AuditAction::Use, Some(name), principal, now_ms);
                (self.stage(batch, event)?, true)
            }
        };
        Ok((event, new_minute))
    }

    /// Record that the batch holding `event` was written.
    pub(crate) fn committed(&self, event: &AuditEvent) {
        let mut state = self.lock();
        state.next_seq = state.next_seq.max(event.seq + 1);
        if event.action == AuditAction::Use {
            let minute = event.ms / MINUTE_MS;
            state.uses.retain(|_, open| open.ms / MINUTE_MS == minute);
            if let Some(name) = &event.name {
                state
                    .uses
                    .insert((name.clone(), event.principal.clone()), event.clone());
            }
        }
    }
}

/// The events `filter` picks, newest first.
pub(crate) fn read(rows: &dyn Rows, filter: &AuditFilter) -> Result<Vec<AuditEvent>, VaultError> {
    let mut events = Vec::new();
    for (key, bytes) in rows.scan(Family::Audit, &[])?.into_iter().rev() {
        let event = decode(&key, &bytes)?;
        if filter.name.is_some() && event.name != filter.name {
            continue;
        }
        events.push(event);
        if filter.limit.is_some_and(|limit| events.len() >= limit) {
            break;
        }
    }
    Ok(events)
}

/// Stage the deletion of every row older than `cutoff_ms`; how many.
pub(crate) fn stage_prune(
    rows: &dyn Rows,
    batch: &mut Batch,
    cutoff_ms: u64,
) -> Result<usize, VaultError> {
    let mut pruned = 0;
    for (key, bytes) in rows.scan(Family::Audit, &[])? {
        if decode(&key, &bytes)?.ms < cutoff_ms {
            batch.delete(Family::Audit, key);
            pruned += 1;
        }
    }
    Ok(pruned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_round_trips_through_json() {
        let name = EntryName::new("integration.runpod").unwrap();
        let mut event = AuditEvent::new(AuditAction::Rotate, Some(&name), &Principal::User, 5)
            .fingerprint("0011aabb");
        event.previous_fingerprint = Some("ffeeddcc".to_string());
        event.reason = Some(DenyReason::Agent);
        let json = serde_json::to_vec(&event).unwrap();
        assert_eq!(serde_json::from_slice::<AuditEvent>(&json).unwrap(), event);
    }

    #[test]
    fn sequence_keys_sort_numerically() {
        assert!(key(255) < key(256));
        assert!(key(1) < key(u64::MAX));
    }
}
