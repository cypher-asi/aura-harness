use crate::support::{note, path, root_id, Fixture};
use aura_store_notes::{NotesStoreError, Root, Roots};

#[test]
fn a_note_resolves_inside_its_root() {
    let fx = Fixture::new();
    let file = fx.roots.resolve(&note("a/b.md")).unwrap();
    assert_eq!(file, fx.root_dir().join("a").join("b.md"));
}

#[cfg(unix)]
#[test]
fn a_symlink_out_of_the_root_is_refused() {
    let fx = Fixture::new();
    let outside = fx.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.md"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, fx.root_dir().join("link")).unwrap();
    let err = fx.roots.resolve(&note("link/secret.md")).unwrap_err();
    assert!(matches!(err, NotesStoreError::OutsideRoot(_)), "{err}");
    let err = fx.roots.resolve(&note("link/new.md")).unwrap_err();
    assert!(matches!(err, NotesStoreError::OutsideRoot(_)), "{err}");
}

#[test]
fn an_unknown_root_is_refused() {
    let fx = Fixture::new();
    let other =
        aura_core_notes::NoteRef::new(aura_core_notes::RootId::new("nope").unwrap(), path("a.md"));
    assert!(matches!(
        fx.roots.resolve(&other),
        Err(NotesStoreError::UnknownRoot(_))
    ));
}

#[test]
fn roots_are_added_once_and_get_fresh_ids() {
    let fx = Fixture::new();
    let mut roots = fx.roots.clone();
    let again = Root::new(root_id(), fx.dir.path().join("elsewhere"));
    assert!(!roots.add(again), "same id");
    let id = roots.fresh_id("Home").unwrap();
    assert_eq!(id.as_str(), "home-2");
    assert_eq!(
        Roots::default().fresh_id("My Notes!").unwrap().as_str(),
        "my-notes"
    );
    assert_eq!(Roots::default().fresh_id("日本").unwrap().as_str(), "notes");
    assert!(roots.add(Root::new(id.clone(), fx.dir.path().join("x"))));
    assert!(roots.remove(&id).is_some());
}

#[test]
fn files_on_disk_map_back_to_notes() {
    let fx = Fixture::new();
    let file = fx.root_dir().join("w").join("a.md");
    assert_eq!(fx.roots.locate(&file), Some(note("w/a.md")));
    assert_eq!(fx.roots.locate(&fx.dir.path().join("x.md")), None);
}
