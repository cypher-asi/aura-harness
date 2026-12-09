use crate::support::{note, Fixture};
use aura_core_notes::limits::TRASH_KEEP;
use aura_store_notes::trash::Trash;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[test]
fn a_trashed_note_can_be_restored_where_it_was() {
    let fx = Fixture::new();
    let trash = Trash::open(fx.dir.path().join("trash")).unwrap();
    let a = fx.put("w/a.md", "keep me");
    let entry = trash.trash(&fx.roots, &a, 1_000).unwrap();
    assert!(!fx.root_dir().join("w/a.md").exists());
    assert_eq!(trash.list().unwrap(), std::slice::from_ref(&entry));
    let back = trash.restore(&fx.roots, &entry.id).unwrap();
    assert_eq!(back, a);
    assert_eq!(fx.read("w/a.md"), "keep me");
    assert!(trash.list().unwrap().is_empty());
}

#[test]
fn a_restore_never_overwrites() {
    let fx = Fixture::new();
    let trash = Trash::open(fx.dir.path().join("trash")).unwrap();
    let a = fx.put("a.md", "old");
    let entry = trash.trash(&fx.roots, &a, 1).unwrap();
    fx.put("a.md", "new");
    assert_eq!(trash.restore(&fx.roots, &entry.id).unwrap(), note("a 2.md"));
    assert_eq!(fx.read("a.md"), "new");
    assert_eq!(fx.read("a 2.md"), "old");
}

#[test]
fn folders_go_to_the_trash_whole() {
    let fx = Fixture::new();
    let trash = Trash::open(fx.dir.path().join("trash")).unwrap();
    fx.put("f/a.md", "a");
    let entry = trash.trash(&fx.roots, &note("f"), 5).unwrap();
    assert!(entry.folder);
    trash.restore(&fx.roots, &entry.id).unwrap();
    assert_eq!(fx.read("f/a.md"), "a");
}

#[test]
fn entries_are_purged_after_thirty_days() {
    let fx = Fixture::new();
    let trash = Trash::open(fx.dir.path().join("trash")).unwrap();
    let keep_ms = u64::try_from(TRASH_KEEP.as_millis()).unwrap();
    trash
        .trash(&fx.roots, &fx.put("old.md", ""), DAY_MS)
        .unwrap();
    trash
        .trash(&fx.roots, &fx.put("new.md", ""), 20 * DAY_MS)
        .unwrap();
    assert_eq!(trash.purge_expired(DAY_MS + keep_ms).unwrap(), 0);
    assert_eq!(trash.purge_expired(DAY_MS + keep_ms + 1).unwrap(), 1);
    let left = trash.list().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].from, note("new.md"));
}

#[test]
fn ids_that_could_leave_the_trash_are_refused() {
    let fx = Fixture::new();
    let trash = Trash::open(fx.dir.path().join("trash")).unwrap();
    for id in ["", "..", "../notes", "a/b"] {
        assert!(trash.purge(id).is_err(), "{id:?}");
    }
}
