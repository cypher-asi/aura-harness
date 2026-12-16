use crate::support::{note, path, root_id, Fixture};
use aura_core_notes::naming::NoteDate;
use aura_core_notes::{FileBody, LineEnding};
use aura_store_notes::files::{
    create_folder, create_named, create_note, digest, move_to, open, remove_empty_folder, rename,
    rename_from_first_line, save,
};
use aura_store_notes::NotesStoreError;

const DAY: NoteDate = NoteDate {
    year: 2026,
    month: 12,
    day: 9,
};

fn text_of(body: &FileBody) -> &str {
    match body {
        FileBody::Text { text } => text,
        FileBody::Binary { .. } => panic!("binary"),
    }
}

#[test]
fn line_endings_and_the_last_newline_survive_a_save() {
    let fx = Fixture::new();
    let note = fx.put("crlf.md", "a\r\nb");
    let opened = open(&fx.roots, &note).unwrap();
    assert_eq!(opened.meta.line_ending, LineEnding::CrLf);
    assert_eq!(text_of(&opened.body), "a\nb");
    let written = save(&fx.roots, &note, &opened.meta, "a\nb\nc").unwrap();
    assert_eq!(fx.read("crlf.md"), "a\r\nb\r\nc");
    assert_eq!(written, digest(b"a\r\nb\r\nc"));
}

#[test]
fn binary_files_open_read_only_and_refuse_saves() {
    let fx = Fixture::new();
    let note = fx.put("pic.png", [0_u8, 159, 146, 150]);
    let opened = open(&fx.roots, &note).unwrap();
    assert!(opened.meta.read_only);
    assert_eq!(opened.body, FileBody::Binary { byte_len: 4 });
    assert!(matches!(
        save(&fx.roots, &note, &opened.meta, "x"),
        Err(NotesStoreError::ReadOnly(_))
    ));
}

#[test]
fn a_missing_note_says_so() {
    let fx = Fixture::new();
    assert!(matches!(
        open(&fx.roots, &note("none.md")),
        Err(NotesStoreError::NotFound(_))
    ));
}

#[test]
fn new_notes_are_dated_and_empty() {
    let fx = Fixture::new();
    let first = create_note(&fx.roots, &root_id(), None, DAY).unwrap();
    let second = create_note(&fx.roots, &root_id(), None, DAY).unwrap();
    assert_eq!(first, note("2026-12-09.md"));
    assert_eq!(second, note("2026-12-09 2.md"));
    assert_eq!(fx.read("2026-12-09.md"), "");
    create_folder(&fx.roots, &root_id(), None, "work").unwrap();
    let inside = create_note(&fx.roots, &root_id(), Some(&path("work")), DAY).unwrap();
    assert_eq!(inside, note("work/2026-12-09.md"));
}

#[test]
fn a_dated_note_is_renamed_once_from_its_first_line() {
    let fx = Fixture::new();
    fx.put("Weekly plan.md", "taken");
    let dated = fx.put("2026-12-09.md", "");
    let renamed = rename_from_first_line(&fx.roots, &dated, "# Weekly plan\n")
        .unwrap()
        .unwrap();
    assert_eq!(renamed, note("Weekly plan 2.md"));
    assert_eq!(
        rename_from_first_line(&fx.roots, &renamed, "# Other\n").unwrap(),
        None,
        "a chosen name stays"
    );
}

#[test]
fn rename_and_move_refuse_to_overwrite() {
    let fx = Fixture::new();
    let a = fx.put("a.md", "a");
    fx.put("b.md", "b");
    assert!(matches!(
        rename(&fx.roots, &a, "b.md"),
        Err(NotesStoreError::Exists(_))
    ));
    let renamed = rename(&fx.roots, &a, "c.md").unwrap();
    create_folder(&fx.roots, &root_id(), None, "f").unwrap();
    let moved = move_to(&fx.roots, &renamed, &root_id(), Some(&path("f"))).unwrap();
    assert_eq!(moved, note("f/c.md"));
    assert_eq!(fx.read("f/c.md"), "a");
    let folder = note("f");
    assert!(move_to(&fx.roots, &folder, &root_id(), Some(&path("f"))).is_err());
}

#[test]
fn only_empty_folders_are_removed() {
    let fx = Fixture::new();
    fx.put("full/a.md", "a");
    std::fs::create_dir(fx.root_dir().join("empty")).unwrap();
    assert!(matches!(
        remove_empty_folder(&fx.roots, &root_id(), &path("full")),
        Err(NotesStoreError::NotEmpty(_))
    ));
    remove_empty_folder(&fx.roots, &root_id(), &path("empty")).unwrap();
    assert!(!fx.root_dir().join("empty").exists());
}

#[test]
fn named_notes_get_md_and_never_clash() {
    let fx = Fixture::new();
    assert_eq!(
        create_named(&fx.roots, &root_id(), None, "Plan").unwrap(),
        note("Plan.md")
    );
    assert_eq!(
        create_named(&fx.roots, &root_id(), None, "Plan").unwrap(),
        note("Plan 2.md")
    );
    assert_eq!(
        create_named(&fx.roots, &root_id(), None, "x.txt").unwrap(),
        note("x.txt")
    );
    assert!(create_named(&fx.roots, &root_id(), None, "../out").is_err());
}
