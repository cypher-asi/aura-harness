//! The Notes stores: round trips in both modes, the import's
//! idempotency, moving a note's chats, and the key layout.

use super::*;
use crate::RocksStore;
use aura_core_notes::{NotePath, RootId};
use std::collections::BTreeMap;
use tempfile::TempDir;

fn opened(sealed: bool) -> (RocksStore, TempDir) {
    let dir = TempDir::new().unwrap();
    let store = if sealed {
        let cipher = std::sync::Arc::new(crate::seal::SealCipher::new(&[7u8; 32]));
        RocksStore::open_sealed(dir.path(), false, Some(cipher)).unwrap()
    } else {
        RocksStore::open(dir.path(), false).unwrap()
    };
    (store, dir)
}

fn record(kind: EntityKind, label: &str) -> EntityRecord {
    EntityRecord {
        key: EntityKey::new(kind, label),
        label: label.to_owned(),
        aliases: Vec::new(),
        fields: BTreeMap::from([("role".to_owned(), "lead".to_owned())]),
        updated_ms: 1,
    }
}

fn note(path: &str) -> NoteRef {
    NoteRef::new(RootId::new("home").unwrap(), NotePath::new(path).unwrap())
}

use aura_core_notes::NoteRef;

fn chat(id: &str, path: &str) -> ArchivedChat {
    ArchivedChat {
        id: id.to_owned(),
        note: note(path),
        title: format!("Chat {id}"),
        model: Some("claude-sonnet-4-5".to_owned()),
        turns: vec![ArchivedTurn {
            role: ChatRole::User,
            text: "hi".to_owned(),
            attached_name: None,
            tools: None,
        }],
    }
}

#[test]
fn entity_fields_round_trip_in_both_modes() {
    for sealed in [false, true] {
        let (store, _dir) = opened(sealed);
        let entities = NoteEntityStore::for_store(&store);
        let ana = record(EntityKind::Person, "Ana / Lopez");
        entities.put(&ana).unwrap();
        entities.put(&record(EntityKind::Topic, "plan")).unwrap();
        assert_eq!(entities.get(&ana.key).unwrap(), Some(ana.clone()));
        assert_eq!(
            entities.list(Some(EntityKind::Person)).unwrap(),
            std::slice::from_ref(&ana)
        );
        assert_eq!(entities.list(None).unwrap().len(), 2);
        entities.remove(&ana.key).unwrap();
        assert_eq!(entities.get(&ana.key).unwrap(), None);
    }
}

#[test]
fn the_import_never_replaces_what_the_user_wrote() {
    let (store, _dir) = opened(false);
    let entities = NoteEntityStore::for_store(&store);
    let mut mine = record(EntityKind::Person, "ana");
    mine.fields.insert("role".into(), "mine".into());
    entities.put(&mine).unwrap();
    let imported = [
        record(EntityKind::Person, "ana"),
        record(EntityKind::Topic, "x"),
    ];
    assert_eq!(entities.put_missing(&imported).unwrap(), 1);
    assert_eq!(
        entities.get(&mine.key).unwrap().unwrap().fields["role"],
        "mine"
    );
}

#[test]
fn chats_import_once_and_list_by_note() {
    for sealed in [false, true] {
        let (store, _dir) = opened(sealed);
        let archive = NoteChatArchive::for_store(&store);
        let chats = [chat("1", "a.md"), chat("2", "a.md"), chat("3", "ab.md")];
        assert_eq!(archive.import(&chats).unwrap(), 3);
        assert_eq!(
            archive.import(&chats).unwrap(),
            0,
            "a second import adds nothing"
        );
        assert_eq!(archive.for_note(&note("a.md")).unwrap().len(), 2);
        assert_eq!(archive.get("3").unwrap(), Some(chats[2].clone()));
        assert_eq!(archive.get("9").unwrap(), None);
    }
}

#[test]
fn chats_follow_a_moved_note_or_folder() {
    let (store, _dir) = opened(false);
    let archive = NoteChatArchive::for_store(&store);
    archive
        .import(&[
            chat("1", "f/a.md"),
            chat("2", "f/g/b.md"),
            chat("3", "fa.md"),
        ])
        .unwrap();
    assert_eq!(archive.move_note(&note("f"), &note("h")).unwrap(), 2);
    assert_eq!(archive.get("2").unwrap().unwrap().note, note("h/g/b.md"));
    assert_eq!(archive.for_note(&note("h/a.md")).unwrap().len(), 1);
    assert!(archive.for_note(&note("f/a.md")).unwrap().is_empty());
    assert_eq!(archive.get("3").unwrap().unwrap().note, note("fa.md"));
}

#[test]
fn bad_chat_ids_are_refused() {
    let (store, _dir) = opened(false);
    let archive = NoteChatArchive::for_store(&store);
    assert!(matches!(
        archive.import(&[chat("a\0b", "a.md")]),
        Err(NotesDbError::InvalidChatId(_))
    ));
    assert!(archive.get("").is_err());
}

#[test]
fn the_families_are_opened_and_sealed() {
    for family in [crate::cf::NOTE_ENTITIES, crate::cf::NOTE_CHAT_ARCHIVE] {
        assert!(crate::migrate::ALL_CFS.contains(&family));
        assert!(crate::SEALED_VALUE_CFS.contains(&family));
    }
}
