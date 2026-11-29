//! Memory changes as kernel records: each one a transaction in the
//! agent's record, ordered with the rest, folded into the index, and
//! replayed like any other entry.

use super::*;
use crate::ReplayConsumer;
use aura_core_types::memory::MemoryBook;
use aura_core_types::{MemoryId, RecordEntry};
use aura_store_db::RocksStore;
use std::sync::Mutex;

#[derive(Debug, Default)]
struct Seen(Mutex<Vec<u64>>);

impl RecordObserver for Seen {
    fn on_entry(&self, entry: &RecordEntry) {
        self.0.lock().unwrap().push(entry.seq);
    }
}

fn store() -> (Arc<dyn Store>, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().unwrap();
    (Arc::new(RocksStore::open(dir.path(), false).unwrap()), dir)
}

fn agent_author(agent: AgentId) -> MemoryAuthor {
    MemoryAuthor::Agent { agent }
}

#[test]
fn add_edit_and_remove_each_record_one_kernel_transaction() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let seen = Arc::new(Seen::default());
    let observer: Arc<dyn RecordObserver> = seen.clone();
    let id = MemoryId::generate();
    let by = agent_author(agent);
    let add = MemoryChange::Add {
        id,
        text: "Deploys go through staging".into(),
        tags: vec!["deploy".into()],
    };
    let added = record_memory(&store, agent, add, by, Some(&observer)).unwrap();
    assert_eq!(added.seq, 1);
    assert_eq!(
        added.memory.as_ref().unwrap().text,
        "Deploys go through staging"
    );
    let edit = MemoryChange::Edit {
        id,
        text: Some("Deploys go through staging, then prod".into()),
        tags: None,
    };
    let edited = record_memory(&store, agent, edit, by, Some(&observer)).unwrap();
    assert_eq!(edited.memory.unwrap().changed_seq, 2);
    let removed = record_memory(
        &store,
        agent,
        MemoryChange::Remove { id },
        by,
        Some(&observer),
    )
    .unwrap();
    assert_eq!((removed.seq, removed.memory), (3, None));

    let entries = store.scan_record(agent, 1, 10).unwrap();
    assert_eq!(entries.len(), 3);
    for entry in &entries {
        assert_eq!(entry.tx.tx_type, TransactionType::System);
        assert!(entry.tx.memory_payload().is_some());
    }
    assert_eq!(
        *seen.0.lock().unwrap(),
        [1, 2, 3],
        "the observer heard each"
    );
}

#[test]
fn a_refused_change_writes_nothing() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let missing = MemoryChange::Remove {
        id: MemoryId::generate(),
    };
    let refused = record_memory(&store, agent, missing, MemoryAuthor::User, None);
    assert!(matches!(
        refused,
        Err(MemoryError::Refused(MemoryRefusal::Missing(_)))
    ));
    let empty = MemoryChange::Add {
        id: MemoryId::generate(),
        text: " ".into(),
        tags: vec![],
    };
    assert!(record_memory(&store, agent, empty, MemoryAuthor::User, None).is_err());
    assert_eq!(store.get_head_seq(agent).unwrap(), 0);
}

#[test]
fn replay_of_a_log_with_memory_records_passes_and_rebuilds_the_same_memories() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let mut ids = Vec::new();
    for n in 0..5 {
        let id = MemoryId::generate();
        ids.push(id);
        let add = MemoryChange::Add {
            id,
            text: format!("memory {n}"),
            tags: vec![],
        };
        record_memory(&store, agent, add, MemoryAuthor::User, None).unwrap();
    }
    record_memory(
        &store,
        agent,
        MemoryChange::Remove { id: ids[0] },
        MemoryAuthor::User,
        None,
    )
    .unwrap();
    let replay = ReplayConsumer::new(
        Arc::clone(&store),
        Arc::new(aura_store_snapshot::NoopSnapshotStore),
        agent,
        1,
        50,
    );
    replay.run().expect("replay over memory records passes");
    let folded: MemoryBook = aura_store_record::fold_memory_book(store.as_ref(), agent).unwrap();
    assert_eq!(store.memory_book(agent).unwrap(), folded);
    assert_eq!(folded.memories.len(), 4);
}

#[test]
fn a_change_names_the_turn_it_was_made_in() {
    let (store, _dir) = store();
    let agent = AgentId::generate();
    let prompt = Transaction::new_chained(
        agent,
        TransactionType::UserPrompt,
        bytes::Bytes::from_static(b"remember this"),
        None,
    );
    write_system_entry(&store, agent, &prompt).unwrap();
    let add = MemoryChange::Add {
        id: MemoryId::generate(),
        text: "x".into(),
        tags: vec![],
    };
    record_memory(&store, agent, add, agent_author(agent), None).unwrap();
    let entry = store.get_record_entry(agent, 2).unwrap();
    assert_eq!(entry.tx.memory_payload().unwrap().turn, Some(prompt.hash));
}
