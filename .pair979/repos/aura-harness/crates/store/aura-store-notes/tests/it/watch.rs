use crate::support::{note, Fixture};
use aura_store_notes::files::digest;
use aura_store_notes::watch::{changes_of, ChangeKind, FileChange, NoteWatcher, OwnWrites};
use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Event, EventKind};
use std::time::Duration;

#[test]
fn events_become_note_changes_without_hidden_or_temp_files() {
    let fx = Fixture::new();
    fx.put("a.md", "x");
    let dir = fx.root_dir();
    let event = Event::new(EventKind::Modify(ModifyKind::Any))
        .add_path(dir.join("a.md"))
        .add_path(dir.join(".aura-notes-1-1.tmp"))
        .add_path(dir.join(".textcat-x"))
        .add_path(fx.dir.path().join("elsewhere.md"));
    assert_eq!(
        changes_of(&fx.roots, &event),
        [FileChange {
            note: note("a.md"),
            kind: ChangeKind::Changed
        }]
    );
    let gone = Event::new(EventKind::Remove(RemoveKind::File)).add_path(dir.join("b.md"));
    assert_eq!(changes_of(&fx.roots, &gone)[0].kind, ChangeKind::Removed);
}

#[test]
fn the_apps_own_write_is_recognised_by_hash() {
    let mut own = OwnWrites::default();
    let a = note("a.md");
    own.wrote(&a, digest(b"mine"));
    assert!(own.is_own(&a, &digest(b"mine")));
    assert!(!own.is_own(&a, &digest(b"theirs")));
    own.forget(&a);
    assert!(!own.is_own(&a, &digest(b"mine")));
}

#[tokio::test]
async fn the_watcher_reports_an_outside_write() {
    let fx = Fixture::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let _watcher = NoteWatcher::start(&fx.roots, move |change| {
        let _ = tx.send(change);
    })
    .unwrap();
    std::fs::write(fx.root_dir().join("new.md"), "hi").unwrap();
    let seen = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(change) = rx.recv().await {
            if change.note == note("new.md") {
                return change;
            }
        }
        panic!("the watcher stopped");
    })
    .await
    .expect("no event for an outside write");
    assert_eq!(seen.kind, ChangeKind::Changed);
    let _ = EventKind::Create(CreateKind::File);
}
