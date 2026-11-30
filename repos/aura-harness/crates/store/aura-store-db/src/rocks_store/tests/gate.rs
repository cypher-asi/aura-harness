//! The write gate: refused appends write nothing and say why; the cloud
//! mirror's batches and stores without a gate append as before.

use super::support::*;
use crate::error::StoreError;
use crate::rocks_store::{RocksStore, WriteGate};
use crate::store::{ReadStore, WriteStore};
use aura_core_types::{AgentId, RecordEntry};
use std::sync::Arc;

/// Refuses appends to `blocked`, and turns of `busy` too.
struct Gate {
    blocked: AgentId,
    busy: AgentId,
}

impl WriteGate for Gate {
    fn refuse_append(&self, agent_id: AgentId) -> Option<String> {
        (agent_id == self.blocked).then(|| "another device holds it".to_string())
    }

    fn refuse_turn(&self, agent_id: AgentId) -> Option<String> {
        self.refuse_append(agent_id)
            .or_else(|| (agent_id == self.busy).then(|| "the buffer is full".to_string()))
    }
}

fn entry(agent_id: AgentId, seq: u64) -> RecordEntry {
    RecordEntry::builder(seq, create_test_tx(agent_id)).build()
}

fn gated() -> (RocksStore, tempfile::TempDir, AgentId, AgentId) {
    let (store, dir) = create_test_store();
    let (blocked, busy) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    store
        .set_write_gate(Arc::new(Gate { blocked, busy }))
        .unwrap();
    (store, dir, blocked, busy)
}

fn assert_read_only(result: Result<(), StoreError>, blocked: AgentId) {
    match result {
        Err(StoreError::ReadOnly { agent_id, why }) => {
            assert_eq!(agent_id, blocked);
            assert_eq!(why, "another device holds it");
        }
        other => panic!("expected ReadOnly, got {other:?}"),
    }
}

#[test]
fn every_kernel_append_to_a_refused_agent_writes_nothing() {
    let (store, _dir, blocked, _) = gated();
    assert_read_only(
        store.append_entry_direct(blocked, 1, &entry(blocked, 1)),
        blocked,
    );
    assert_read_only(
        store.append_entries_batch(blocked, 1, &[entry(blocked, 1), entry(blocked, 2)]),
        blocked,
    );
    let tx = create_test_tx(blocked);
    store.enqueue_tx(&tx).unwrap();
    let (token, _) = store.dequeue_tx(blocked).unwrap().unwrap();
    assert_read_only(
        store.append_entry_dequeued(blocked, 1, &entry(blocked, 1), token),
        blocked,
    );
    assert_eq!(store.get_head_seq(blocked).unwrap(), 0);
    assert!(store.scan_record(blocked, 1, 10).unwrap().is_empty());
    assert!(store.has_pending_tx(blocked).unwrap(), "the inbox keeps it");
}

#[test]
fn other_agents_and_replica_batches_still_land() {
    let (store, _dir, blocked, busy) = gated();
    store.append_entry_direct(busy, 1, &entry(busy, 1)).unwrap();
    assert_eq!(
        store.get_head_seq(busy).unwrap(),
        1,
        "a full buffer still commits"
    );
    let mirrored = [entry(blocked, 1), entry(blocked, 2)];
    store.append_replica_batch(blocked, 1, &mirrored).unwrap();
    assert_eq!(store.get_head_seq(blocked).unwrap(), 2);
}

#[test]
fn a_replica_batch_still_refuses_gaps() {
    let (store, _dir, blocked, _) = gated();
    let gapped = [entry(blocked, 1), entry(blocked, 3)];
    let err = store.append_replica_batch(blocked, 1, &gapped).unwrap_err();
    assert!(matches!(
        err,
        StoreError::SequenceMismatch {
            expected: 2,
            actual: 3
        }
    ));
    assert_eq!(store.get_head_seq(blocked).unwrap(), 0);
}

#[test]
fn turns_follow_the_gate() {
    let (store, _dir, blocked, busy) = gated();
    assert_eq!(
        store.turn_refusal(blocked).as_deref(),
        Some("another device holds it")
    );
    assert_eq!(
        store.turn_refusal(busy).as_deref(),
        Some("the buffer is full")
    );
    assert_eq!(store.turn_refusal(AgentId::new([3; 32])), None);
}

#[test]
fn a_store_without_a_gate_refuses_nothing() {
    let (store, _dir) = create_test_store();
    let agent = AgentId::new([1; 32]);
    assert_eq!(store.turn_refusal(agent), None);
    store
        .append_entry_direct(agent, 1, &entry(agent, 1))
        .unwrap();
    store
        .append_entries_batch(agent, 2, &[entry(agent, 2)])
        .unwrap();
    assert_eq!(store.get_head_seq(agent).unwrap(), 2);
}

#[test]
fn a_gate_is_set_once() {
    let (store, _dir, blocked, busy) = gated();
    let again = store.set_write_gate(Arc::new(Gate { blocked, busy }));
    assert!(matches!(again, Err(StoreError::Backend(_))));
}
