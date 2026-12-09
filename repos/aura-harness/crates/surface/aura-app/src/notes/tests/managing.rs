//! Creating, moving and trashing; search and Details; textcat's offer.

use super::{failed, note, Fixture};
use crate::notes::TextcatSource;
use aura_core_notes::{EntityKey, EntityKind, EntityRecord, NotePath, RootId};
use aura_store_notes::trash::Trash;
use aura_ui::events::{NotesRequest, NotesUpdate};
use std::collections::BTreeMap;

fn root() -> RootId {
    RootId::new("notes").unwrap()
}

#[test]
fn a_new_note_is_dated_listed_and_opened() {
    let mut fx = Fixture::opened();
    let sent = fx.ask(NotesRequest::Create {
        root: root(),
        folder: None,
        name: None,
    });
    let Some(NotesUpdate::Created(created)) = sent.first() else {
        panic!("{sent:?}");
    };
    assert!(aura_core_notes::naming::is_dated_name(
        created.path.file_name()
    ));
    assert!(sent.iter().any(|u| matches!(u, NotesUpdate::Folder { .. })));
    assert!(sent.iter().any(|u| matches!(u, NotesUpdate::Opened(_))));
    let named = fx.ask(NotesRequest::Create {
        root: root(),
        folder: None,
        name: Some("Ideas".into()),
    });
    assert_eq!(named.first(), Some(&NotesUpdate::Created(note("Ideas.md"))));
}

#[test]
fn a_moved_note_keeps_its_unsaved_text_and_edit_switch() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "x\n");
    fx.ask(NotesRequest::OpenNote(note("a.md")));
    fx.ask(NotesRequest::SetEditSwitch {
        note: note("a.md"),
        on: true,
    });
    fx.ask(NotesRequest::Edited {
        note: note("a.md"),
        edits: vec![aura_core_notes::TextEdit::insert(0, "y")],
    });
    fx.ask(NotesRequest::CreateFolder {
        root: root(),
        parent: None,
        name: "f".into(),
    });
    let sent = fx.ask(NotesRequest::Move {
        note: note("a.md"),
        root: root(),
        folder: Some(NotePath::new("f").unwrap()),
    });
    assert!(sent.contains(&NotesUpdate::Moved {
        from: note("a.md"),
        to: note("f/a.md"),
    }));
    assert_eq!(fx.read("f/a.md"), "yx\n", "saved before it moved");
    assert!(fx.service.may_edit(&note("f/a.md")));
}

#[test]
fn a_trashed_note_comes_back_from_recently_deleted() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "keep\n");
    let sent = fx.ask(NotesRequest::Trash(note("a.md")));
    assert!(sent.contains(&NotesUpdate::Removed(note("a.md"))));
    let Some(NotesUpdate::SetTrash(entries)) = sent.last() else {
        panic!("{sent:?}");
    };
    let sent = fx.ask(NotesRequest::Restore(entries[0].id.clone()));
    assert!(sent.contains(&NotesUpdate::Created(note("a.md"))));
    assert_eq!(fx.read("a.md"), "keep\n");
}

#[test]
fn old_trash_is_purged_when_the_service_starts() {
    let fx = Fixture::opened();
    let old = fx.put("old.md", "");
    let trash = Trash::open(fx.dir.path().join("data").join("notes-trash")).unwrap();
    trash.trash(&fx.service.roots, &old, 1).unwrap();
    let dir = fx.dir;
    drop(fx.service);
    let again = Fixture::in_dir(dir, TextcatSource::None);
    let trash = Trash::open(again.dir.path().join("data").join("notes-trash")).unwrap();
    assert!(trash.list().unwrap().is_empty());
}

#[test]
fn search_finds_names_labels_and_contents() {
    let mut fx = Fixture::opened();
    fx.put("Budget.md", "#money for @ana");
    fx.put("other.md", "the budget is tight");
    let sent = fx.ask(NotesRequest::Search("budget".into()));
    let Some(NotesUpdate::Search(found)) = sent.first() else {
        panic!("{sent:?}");
    };
    assert_eq!(found.names, [note("Budget.md")]);
    assert_eq!(found.contents.len(), 1);
    let sent = fx.ask(NotesRequest::Search("mon".into()));
    let Some(NotesUpdate::Search(found)) = sent.first() else {
        panic!("{sent:?}");
    };
    assert_eq!(found.entities[0].label, "money");
}

#[test]
fn details_show_backlinks_and_keep_what_the_user_wrote() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "met @Ana\n");
    let key = EntityKey::new(EntityKind::Person, "ana");
    let record = EntityRecord {
        key: key.clone(),
        label: "Ana".into(),
        aliases: Vec::new(),
        fields: BTreeMap::from([("role".into(), "design".into())]),
        updated_ms: 0,
    };
    fx.ask(NotesRequest::SaveEntity(record));
    let sent = fx.ask(NotesRequest::Entity(key));
    let Some(NotesUpdate::Entity(detail)) = sent.last() else {
        panic!("{sent:?}");
    };
    assert_eq!(detail.backlinks.len(), 1);
    assert_eq!(detail.record.as_ref().unwrap().fields["role"], "design");
    assert_eq!(detail.summary.as_ref().unwrap().mentions, 1);
}

fn textcat_home(dir: &std::path::Path, root: &std::path::Path) -> std::path::PathBuf {
    let home = dir.join("textcat");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("t.md"), "from textcat\n").unwrap();
    let settings = serde_json::json!({"workspace": {"roots": [root]}, "editor": {"font_size": 18}});
    std::fs::write(home.join("settings.json"), settings.to_string()).unwrap();
    home
}

#[test]
fn textcats_roots_are_offered_once_and_opened_when_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let textcat_root = dir.path().join("tc-notes");
    let home = textcat_home(dir.path(), &textcat_root);
    let mut fx = Fixture::in_dir(dir, TextcatSource::At(home));
    let sent = fx.ask(NotesRequest::Open);
    assert_eq!(
        sent,
        [NotesUpdate::TextcatOffer {
            roots: vec![textcat_root.clone()]
        }]
    );
    let sent = fx.ask(NotesRequest::TextcatOffer { accept: true });
    assert_eq!(failed(&sent), None);
    let roots: Vec<_> = fx
        .service
        .roots
        .all()
        .iter()
        .map(|r| r.dir.clone())
        .collect();
    assert_eq!(roots, [textcat_root]);
    assert_eq!(fx.service.config.settings.editor.font_size, 18);
    let again = fx.ask(NotesRequest::Open);
    assert!(!again
        .iter()
        .any(|u| matches!(u, NotesUpdate::TextcatOffer { .. })));
}

#[test]
fn declining_textcat_makes_the_default_root() {
    let dir = tempfile::tempdir().unwrap();
    let home = textcat_home(dir.path(), &dir.path().join("tc-notes"));
    let mut fx = Fixture::in_dir(dir, TextcatSource::At(home));
    fx.ask(NotesRequest::Open);
    fx.ask(NotesRequest::TextcatOffer { accept: false });
    assert_eq!(fx.service.roots.all()[0].dir, fx.root_dir());
}
