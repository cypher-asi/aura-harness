use super::*;
use aura_context_memory::{Fact, FactSource, MemoryContinuity, MemoryStore};
use aura_core_types::FactId;
use aura_store_db::RocksStore;
use std::sync::Arc;

struct Fixture {
    store: Arc<RocksStore>,
    legacy: MemoryStore,
    keeper: KernelMemory,
    _dir: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(RocksStore::open(dir.path(), false).unwrap());
    let legacy = MemoryStore::new(store.db_handle().clone());
    let keeper = KernelMemory::new(crate::memory::MemoryWriter::new(store.clone(), None));
    Fixture {
        store,
        legacy,
        keeper,
        _dir: dir,
    }
}

fn fact(agent: AgentId, key: &str, value: &str, scope: MemoryScope) -> Fact {
    let now = "2025-01-02T03:04:05Z";
    let mut fact: Fact = serde_json::from_value(serde_json::json!({
        "fact_id": FactId::generate(),
        "agent_id": agent,
        "key": key,
        "value": value,
        "confidence": 0.9,
        "source": FactSource::Extracted,
        "importance": 0.5,
        "access_count": 0,
        "last_accessed": now,
        "created_at": now,
        "updated_at": now,
    }))
    .unwrap();
    fact.continuity = MemoryContinuity {
        scope,
        ..MemoryContinuity::default()
    };
    fact
}

#[test]
fn legacy_agent_facts_come_in_once_as_one_import_and_stay_behind() {
    let f = fixture();
    let (partition, record) = (AgentId::generate(), AgentId::generate());
    f.legacy
        .put_fact(&fact(partition, "port", "8080", MemoryScope::Agent))
        .unwrap();
    f.legacy
        .put_fact(&fact(partition, "editor", "vim", MemoryScope::User))
        .unwrap();
    let mut superseded = fact(partition, "old", "x", MemoryScope::Agent);
    superseded.continuity.status = MemoryStatus::Superseded;
    f.legacy.put_fact(&superseded).unwrap();

    let brought = migrate_legacy_facts(&f.keeper, f.store.as_ref(), &f.legacy, partition, record);
    assert_eq!(brought, Ok(1));
    let memories = f.store.list_memories(record).unwrap();
    let texts: Vec<&str> = memories.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["port: 8080"]);
    assert_eq!(memories[0].created_by, MemoryAuthor::Migration);
    assert_eq!(f.store.get_head_seq(record).unwrap(), 1, "one transaction");

    let again = migrate_legacy_facts(&f.keeper, f.store.as_ref(), &f.legacy, partition, record);
    assert_eq!(again, Ok(0), "runs once");
    assert_eq!(f.store.get_head_seq(record).unwrap(), 1);
    assert_eq!(
        f.legacy.list_facts(partition).unwrap().len(),
        3,
        "legacy rows kept"
    );
}

#[test]
fn a_found_fact_is_recorded_and_finding_its_key_again_edits_it() {
    let f = fixture();
    let (partition, record) = (AgentId::generate(), AgentId::generate());
    let sink = RecordFactSink::new(f.keeper.clone());
    let value = |v: &str| serde_json::Value::String(v.into());
    assert!(
        !sink.keep(partition, "port", &value("8080")),
        "not routed yet"
    );
    sink.route(partition, record);
    assert!(sink.keep(partition, "port", &value("8080")));
    assert!(
        sink.keep(partition, "port", &value("8080")),
        "same again: nothing new"
    );
    assert!(sink.keep(partition, "port", &value("9090")));
    let memories = f.store.list_memories(record).unwrap();
    assert_eq!(memories.len(), 1);
    assert_eq!(memories[0].text, "port: 9090");
    assert_eq!(memories[0].changed_by, MemoryAuthor::Extraction);
    assert_eq!(
        f.store.get_head_seq(record).unwrap(),
        2,
        "an add and an edit"
    );
}
