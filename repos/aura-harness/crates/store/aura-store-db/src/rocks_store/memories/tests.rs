//! The memory index: kept in step with the record by every append path,
//! never ahead of a failed commit, and equal to a fold of the record.

use super::*;
use crate::rocks_store::FaultAt;
use crate::seal::SealCipher;
use crate::store::{ReadStore, WriteStore};
use aura_core_types::memory::{MemoryAuthor, MemoryChange, MemoryPayload};
use aura_core_types::Transaction;

fn entry(agent: AgentId, seq: u64, change: MemoryChange) -> RecordEntry {
    let payload = MemoryPayload::new(change, MemoryAuthor::User, None, seq * 10);
    RecordEntry::builder(seq, Transaction::memory(agent, &payload)).build()
}

fn add(id: MemoryId, text: &str) -> MemoryChange {
    MemoryChange::Add {
        id,
        text: text.into(),
        tags: Vec::new(),
    }
}

fn store() -> (RocksStore, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().unwrap();
    (RocksStore::open(dir.path(), false).unwrap(), dir)
}

fn texts(store: &RocksStore, agent: AgentId) -> Vec<String> {
    let memories = store.list_memories(agent).unwrap();
    memories.into_iter().map(|m| m.text).collect()
}

#[test]
fn add_edit_and_remove_each_append_one_entry_and_update_the_index() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let id = MemoryId::generate();
    store
        .append_entry_direct(agent, 1, &entry(agent, 1, add(id, "first")))
        .unwrap();
    assert_eq!(texts(&store, agent), ["first"]);
    let edit = MemoryChange::Edit {
        id,
        text: Some("second".into()),
        tags: None,
    };
    store
        .append_entry_direct(agent, 2, &entry(agent, 2, edit))
        .unwrap();
    assert_eq!(texts(&store, agent), ["second"]);
    let memory = &store.list_memories(agent).unwrap()[0];
    assert_eq!((memory.created_seq, memory.changed_seq), (1, 2));
    store
        .append_entry_direct(agent, 3, &entry(agent, 3, MemoryChange::Remove { id }))
        .unwrap();
    assert!(texts(&store, agent).is_empty());
    assert_eq!(store.get_head_seq(agent).unwrap(), 3, "one entry each");
    let history = store.memory_history(agent, id).unwrap();
    let seqs: Vec<u64> = history.iter().map(|(seq, _)| *seq).collect();
    assert_eq!(seqs, [1, 2, 3], "the removal keeps the history");
}

#[test]
fn the_index_equals_a_fold_of_the_record_after_mixed_batches() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let ids: Vec<MemoryId> = (0..6).map(|_| MemoryId::generate()).collect();
    let mut changes: Vec<MemoryChange> = ids.iter().map(|id| add(*id, "m")).collect();
    changes.push(MemoryChange::Remove { id: ids[1] });
    changes.push(MemoryChange::Edit {
        id: ids[2],
        text: Some("edited".into()),
        tags: Some(vec!["t".into()]),
    });
    changes.push(add(ids[0], "duplicate, ignored"));
    let entries: Vec<RecordEntry> = (1u64..)
        .zip(changes)
        .map(|(seq, change)| entry(agent, seq, change))
        .collect();
    store.append_entries_batch(agent, 1, &entries[..4]).unwrap();
    for (seq, entry) in (5u64..).zip(&entries[4..]) {
        store.append_entry_direct(agent, seq, entry).unwrap();
    }
    let folded = aura_store_record::fold_memory_book(&store, agent).unwrap();
    assert_eq!(store.indexed_memory_book(agent).unwrap(), folded);
    assert_eq!(folded.memories.len(), 5);
    assert_eq!(folded.memories[&ids[2]].text, "edited");
}

#[test]
fn a_failed_commit_leaves_no_memory_and_a_committed_one_leaves_both() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let id = MemoryId::generate();
    // At the wrong sequence: refused before anything is written.
    let wrong = store.append_entry_direct(agent, 2, &entry(agent, 2, add(id, "x")));
    assert!(wrong.is_err());
    assert!(texts(&store, agent).is_empty());

    store
        .enqueue_tx(&Transaction::memory(
            agent,
            &MemoryPayload::new(add(id, "x"), MemoryAuthor::User, None, 1),
        ))
        .unwrap();
    let (token, _) = store.dequeue_tx(agent).unwrap().unwrap();
    let one = entry(agent, 1, add(id, "queued"));
    let failed = store.append_entry_atomic_with_fault(
        agent,
        1,
        &one,
        token.inbox_seq(),
        FaultAt::BeforeBatchWrite,
    );
    assert!(failed.is_err());
    assert_eq!(store.get_head_seq(agent).unwrap(), 0);
    assert!(texts(&store, agent).is_empty(), "no partial memory");
    let after = store.append_entry_atomic_with_fault(
        agent,
        1,
        &one,
        token.inbox_seq(),
        FaultAt::AfterBatchWrite,
    );
    assert!(after.is_err(), "the caller saw an error");
    assert_eq!(store.get_head_seq(agent).unwrap(), 1);
    assert_eq!(texts(&store, agent), ["queued"], "the commit carried both");
}

#[test]
fn a_replica_batch_updates_the_index_and_rebuild_repairs_it() {
    let (source, _a) = store();
    let (mirror, _b) = store();
    let agent = AgentId::generate();
    let id = MemoryId::generate();
    source
        .append_entry_direct(agent, 1, &entry(agent, 1, add(id, "from the cloud")))
        .unwrap();
    let entries = source.scan_record(agent, 1, 10).unwrap();
    mirror.append_replica_batch(agent, 1, &entries).unwrap();
    assert_eq!(texts(&mirror, agent), ["from the cloud"]);

    let cf_memories = mirror.cf(cf::AGENT_MEMORIES).unwrap();
    mirror
        .db
        .delete_cf(&cf_memories, memory_key(agent, id))
        .unwrap();
    assert!(texts(&mirror, agent).is_empty(), "index lost");
    mirror.rebuild_memories(agent).unwrap();
    assert_eq!(texts(&mirror, agent), ["from the cloud"]);
}

#[test]
fn concurrent_writers_keep_the_sequence_and_the_index_whole() {
    let (store, _dir) = store();
    let store = std::sync::Arc::new(store);
    let agent = AgentId::generate();
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let store = std::sync::Arc::clone(&store);
            std::thread::spawn(move || {
                for _ in 0..10 {
                    loop {
                        let seq = store.get_head_seq(agent).unwrap() + 1;
                        let one = entry(agent, seq, add(MemoryId::generate(), "m"));
                        if store.append_entry_direct(agent, seq, &one).is_ok() {
                            break;
                        }
                    }
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let seqs: Vec<u64> = store
        .scan_record(agent, 1, 1_000)
        .unwrap()
        .iter()
        .map(|e| e.seq)
        .collect();
    assert_eq!(seqs, (1..=80).collect::<Vec<_>>(), "no gaps, no duplicates");
    assert_eq!(store.list_memories(agent).unwrap().len(), 80);
    let folded = aura_store_record::fold_memory_book(store.as_ref(), agent).unwrap();
    assert_eq!(store.indexed_memory_book(agent).unwrap(), folded);
}

#[test]
fn the_index_is_sealed_and_in_every_column_family_list() {
    assert!(crate::migrate::ALL_CFS.contains(&cf::AGENT_MEMORIES));
    assert!(crate::SEALED_VALUE_CFS.contains(&cf::AGENT_MEMORIES));
    let dir = tempfile::TempDir::new().unwrap();
    let cipher = std::sync::Arc::new(SealCipher::new(&[7; 32]));
    let store = RocksStore::open_sealed(dir.path(), false, Some(cipher)).unwrap();
    let agent = AgentId::generate();
    let id = MemoryId::generate();
    store
        .append_entry_direct(agent, 1, &entry(agent, 1, add(id, "secret plan")))
        .unwrap();
    assert_eq!(texts(&store, agent), ["secret plan"]);
    let cf_memories = store.cf(cf::AGENT_MEMORIES).unwrap();
    let raw = store
        .db
        .get_cf(&cf_memories, memory_key(agent, id))
        .unwrap()
        .unwrap();
    assert!(SealCipher::is_sealed(&raw));
    assert!(!raw.windows(6).any(|w| w == b"secret"));
}
