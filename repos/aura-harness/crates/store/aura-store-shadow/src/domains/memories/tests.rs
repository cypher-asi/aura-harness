use super::*;
use aura_core_types::memory::{ImportedMemory, Memory, MemoryAuthor, MemoryChange, MemoryPayload};
use aura_core_types::{AgentId, MemoryId, RecordEntry, Transaction};
use aura_store_db::{SealCipher, WriteStore as _};

fn sealed_store() -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[3; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

/// Append `change` to `agent`'s record at `seq`, as the kernel commits it.
fn commit(store: &RocksStore, agent: AgentId, seq: u64, change: MemoryChange) {
    let payload = MemoryPayload::new(change, MemoryAuthor::User, None, seq * 10);
    let entry = RecordEntry::builder(seq, Transaction::memory(agent, &payload)).build();
    store.append_entry_direct(agent, seq, &entry).unwrap();
}

fn add(id: MemoryId, text: &str) -> MemoryChange {
    MemoryChange::Add {
        id,
        text: text.into(),
        tags: Vec::new(),
    }
}

fn key(agent: AgentId, id: MemoryId) -> Vec<u8> {
    [agent.as_bytes().as_slice(), id.as_bytes().as_slice()].concat()
}

fn text_of(row: &LocalRow) -> String {
    let memory: Memory = serde_json::from_slice(&row.plain).unwrap();
    memory.text
}

#[test]
fn each_memory_is_a_row_keyed_by_its_agent_and_id() {
    let (_dir, store) = sealed_store();
    let (one, two) = (AgentId::generate(), AgentId::generate());
    let (a, b, c) = (
        MemoryId::generate(),
        MemoryId::generate(),
        MemoryId::generate(),
    );
    commit(&store, one, 1, add(a, "the build uses nextest"));
    commit(&store, one, 2, add(b, "main is protected"));
    commit(&store, two, 1, add(c, "deploys go through the queue"));

    let rows = Memories::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.table == Table::AgentMemories));
    let found = rows.iter().find(|row| row.key == key(one, a)).unwrap();
    assert_eq!(
        text_of(found),
        "the build uses nextest",
        "bodies are opened"
    );
    let theirs = rows.iter().find(|row| row.key == key(two, c)).unwrap();
    assert_eq!(text_of(theirs), "deploys go through the queue");
}

#[test]
fn an_edit_changes_its_row_and_a_removal_drops_it() {
    let (_dir, store) = sealed_store();
    let agent = AgentId::generate();
    let (kept, removed) = (MemoryId::generate(), MemoryId::generate());
    commit(&store, agent, 1, add(kept, "first"));
    commit(&store, agent, 2, add(removed, "gone soon"));
    let edit = MemoryChange::Edit {
        id: kept,
        text: Some("second".into()),
        tags: None,
    };
    commit(&store, agent, 3, edit);
    commit(&store, agent, 4, MemoryChange::Remove { id: removed });

    let rows = Memories::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, key(agent, kept));
    assert_eq!(text_of(&rows[0]), "second");
}

#[test]
fn an_import_adds_its_sources_row() {
    let (_dir, store) = sealed_store();
    let agent = AgentId::generate();
    let imported = ImportedMemory {
        id: MemoryId::generate(),
        text: "an old fact".into(),
        tags: Vec::new(),
        created_ms: 5,
        migrated_from: Some("fact-1".into()),
    };
    let import = MemoryChange::Import {
        source: "legacy-facts".into(),
        memories: vec![imported.clone()],
    };
    commit(&store, agent, 1, import);

    let rows = Memories::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(rows.len(), 2, "the memory and the sources");
    assert!(rows.iter().any(|row| row.key == key(agent, imported.id)));
    let sources_key = [agent.as_bytes().as_slice(), &[0xFF; 16]].concat();
    let sources = rows.iter().find(|row| row.key == sources_key).unwrap();
    let applied: Vec<String> = serde_json::from_slice(&sources.plain).unwrap();
    assert_eq!(applied, ["legacy-facts"]);
}

#[test]
fn an_empty_store_has_no_rows() {
    let (_dir, store) = sealed_store();
    assert!(Memories::new(store).rows().unwrap().is_empty());
}

#[test]
fn a_secondary_lists_the_same_rows() {
    let (dir, store) = sealed_store();
    let agent = AgentId::generate();
    commit(&store, agent, 1, add(MemoryId::generate(), "one"));
    commit(&store, agent, 2, add(MemoryId::generate(), "two"));
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();

    let from_primary = Memories::new(Arc::clone(&store)).rows().unwrap();
    let from_secondary = Memories::new(Arc::new(secondary)).rows().unwrap();
    assert_eq!(from_primary.len(), 2);
    assert_eq!(from_primary, from_secondary);
}
