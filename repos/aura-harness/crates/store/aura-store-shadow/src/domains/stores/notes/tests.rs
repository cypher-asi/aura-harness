use super::*;
use aura_core_notes::chats::{ArchivedChat, ArchivedTurn, ChatRole};
use aura_core_notes::{EntityKey, EntityKind, EntityRecord, NotePath, NoteRef, RootId};
use aura_store_db::notes::{NoteChatArchive, NoteEntityStore};
use aura_store_db::SealCipher;

fn sealed_store() -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[3; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

fn entity(label: &str) -> EntityRecord {
    EntityRecord {
        key: EntityKey::new(EntityKind::Person, label),
        label: label.to_owned(),
        aliases: Vec::new(),
        fields: [("role".to_owned(), "lead".to_owned())].into(),
        updated_ms: 1,
    }
}

fn chat(id: &str, path: &str) -> ArchivedChat {
    ArchivedChat {
        id: id.to_owned(),
        note: NoteRef::new(RootId::new("home").unwrap(), NotePath::new(path).unwrap()),
        title: "t".to_owned(),
        model: None,
        turns: vec![ArchivedTurn {
            role: ChatRole::Assistant,
            text: "hello".to_owned(),
            attached_name: None,
            tools: None,
        }],
    }
}

#[test]
fn entities_and_chats_are_rows_without_the_id_index() {
    let (_dir, store) = sealed_store();
    NoteEntityStore::for_store(&store)
        .put(&entity("Ana"))
        .unwrap();
    let archive = NoteChatArchive::for_store(&store);
    archive
        .import(&[chat("1", "a.md"), chat("2", "b.md")])
        .unwrap();

    let rows = Notes::new(Arc::clone(&store)).rows().unwrap();
    let tables: Vec<Table> = rows.iter().map(|row| row.table).collect();
    assert_eq!(
        tables,
        [NOTE_ENTITIES, NOTE_CHAT_ARCHIVE, NOTE_CHAT_ARCHIVE]
    );
    assert_eq!(rows[0].key, b"e/person/ana");
    let opened: EntityRecord = serde_json::from_slice(&rows[0].plain).unwrap();
    assert_eq!(opened, entity("Ana"), "bodies are opened");
    let first: ArchivedChat = serde_json::from_slice(&rows[1].plain).unwrap();
    assert_eq!(first, chat("1", "a.md"));
}

#[test]
fn an_empty_store_has_no_rows() {
    let (_dir, store) = sealed_store();
    assert!(Notes::new(store).rows().unwrap().is_empty());
}
