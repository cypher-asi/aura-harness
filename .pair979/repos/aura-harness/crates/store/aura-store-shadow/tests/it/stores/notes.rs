//! The Notes rows against a real local store and a throwaway Postgres:
//! the first copy, a re-run that writes nothing, a moved note's chats,
//! and bodies that leave sealed.

use crate::pg::TestDb;
use crate::sync::local;
use aura_core_notes::chats::{ArchivedChat, ArchivedTurn, ChatRole};
use aura_core_notes::{EntityKey, EntityKind, EntityRecord, NotePath, NoteRef, RootId};
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::notes::{NoteChatArchive, NoteEntityStore};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::notes::{Notes, NOTE_CHAT_ARCHIVE, NOTE_ENTITIES};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::sync::Arc;

fn note(path: &str) -> NoteRef {
    NoteRef::new(RootId::new("home").unwrap(), NotePath::new(path).unwrap())
}

fn entity(label: &str) -> EntityRecord {
    EntityRecord {
        key: EntityKey::new(EntityKind::Topic, label),
        label: label.to_owned(),
        aliases: Vec::new(),
        fields: [("about".to_owned(), format!("marker-{label}"))].into(),
        updated_ms: 1,
    }
}

fn chat(id: &str, path: &str) -> ArchivedChat {
    ArchivedChat {
        id: id.to_owned(),
        note: note(path),
        title: format!("marker-chat-{id}"),
        model: Some("claude-sonnet-4-5".to_owned()),
        turns: vec![ArchivedTurn {
            role: ChatRole::User,
            text: "marker-turn".to_owned(),
            attached_name: None,
            tools: None,
        }],
    }
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let notes: Arc<dyn Domain> = Arc::new(Notes::new(Arc::clone(store)));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![notes])
}

async fn copied(db: &TestDb, writer: Uuid, code: i16) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(code)
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_pass_copies_and_a_rerun_sends_nothing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    NoteEntityStore::for_store(&store)
        .put(&entity("plan"))
        .unwrap();
    NoteChatArchive::for_store(&store)
        .import(&[chat("1", "a.md"), chat("2", "b.md")])
        .unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("notes", 3, 3));
    assert_eq!(copied(&db, writer, NOTE_ENTITIES.code()).await, 1);
    assert_eq!(copied(&db, writer, NOTE_CHAT_ARCHIVE.code()).await, 2);
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "a re-run sends nothing"
    );
    db.close().await;
}

#[tokio::test]
async fn a_moved_notes_chats_replace_their_rows() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let archive = NoteChatArchive::for_store(&store);
    archive.import(&[chat("1", "a.md")]).unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    archive.move_note(&note("a.md"), &note("b.md")).unwrap();
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (1, 1, 1));
    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 1));
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    NoteEntityStore::for_store(&store)
        .put(&entity("plan"))
        .unwrap();
    NoteChatArchive::for_store(&store)
        .import(&[chat("1", "a.md")])
        .unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let bodies: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT body FROM keyed_rows WHERE writer_id = $1")
            .bind(writer)
            .fetch_all(&db.admin)
            .await
            .unwrap();
    assert_eq!(bodies.len(), 2, "no id rows");
    for body in bodies {
        let shows = body.windows(7).any(|w| w == b"marker-");
        assert!(!shows, "a body says what it holds");
    }
    db.close().await;
}
