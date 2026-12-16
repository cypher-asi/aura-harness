//! Opening, editing, saving, outside changes and conflicts, revisions.

use super::{failed, note, Fixture};
use aura_core_notes::{FileBody, TextEdit};
use aura_store_notes::watch::{ChangeKind, FileChange};
use aura_ui::events::{ChangeSource, NotesRequest, NotesUpdate};

fn edit(fx: &mut Fixture, path: &str, edits: Vec<TextEdit>) {
    let sent = fx.ask(NotesRequest::Edited {
        note: note(path),
        edits,
    });
    assert_eq!(failed(&sent), None);
}

fn disk(fx: &mut Fixture, path: &str, text: &str) -> Vec<NotesUpdate> {
    std::fs::write(fx.root_dir().join(path), text).unwrap();
    fx.service.disk(&FileChange {
        note: note(path),
        kind: ChangeKind::Changed,
    });
    fx.sent()
}

#[test]
fn an_edit_is_saved_in_the_files_own_line_endings() {
    let mut fx = Fixture::opened();
    fx.put("plan.md", "a\r\nb\r\n");
    let sent = fx.ask(NotesRequest::OpenNote(note("plan.md")));
    let Some(NotesUpdate::Opened(view)) = sent.last() else {
        panic!("{sent:?}");
    };
    assert_eq!(
        view.body,
        FileBody::Text {
            text: "a\nb\n".into()
        }
    );
    edit(&mut fx, "plan.md", vec![TextEdit::insert(4, "c\n")]);
    let sent = fx.ask(NotesRequest::Flush);
    assert!(sent.contains(&NotesUpdate::Saved(note("plan.md"))));
    assert_eq!(fx.read("plan.md"), "a\r\nb\r\nc\r\n");
}

#[test]
fn the_apps_own_save_does_not_come_back_as_a_change() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "x\n");
    fx.ask(NotesRequest::OpenNote(note("a.md")));
    edit(&mut fx, "a.md", vec![TextEdit::insert(0, "y")]);
    fx.ask(NotesRequest::Flush);
    fx.service.disk(&FileChange {
        note: note("a.md"),
        kind: ChangeKind::Changed,
    });
    assert!(fx.sent().is_empty());
}

#[test]
fn an_outside_change_merges_into_unsaved_text_and_both_are_saved() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "one\ntwo\nthree\n");
    fx.ask(NotesRequest::OpenNote(note("a.md")));
    edit(&mut fx, "a.md", vec![TextEdit::replace(0..3, "ONE")]);
    let sent = disk(&mut fx, "a.md", "one\ntwo\nTHREE\n");
    let Some(NotesUpdate::Changed { edits, by, .. }) = sent.first() else {
        panic!("{sent:?}");
    };
    assert_eq!(*by, ChangeSource::Disk);
    assert_eq!(edits.len(), 1);
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("a.md"), "ONE\ntwo\nTHREE\n");
}

#[test]
fn a_conflict_holds_writes_until_the_user_chooses() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "line\n");
    fx.ask(NotesRequest::OpenNote(note("a.md")));
    edit(&mut fx, "a.md", vec![TextEdit::replace(0..4, "mine")]);
    let sent = disk(&mut fx, "a.md", "theirs\n");
    assert!(
        matches!(sent.first(), Some(NotesUpdate::Conflict { theirs, .. }) if theirs == "theirs\n")
    );
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("a.md"), "theirs\n", "nothing written while held");
    fx.ask(NotesRequest::Resolve {
        note: note("a.md"),
        keep_mine: true,
    });
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("a.md"), "mine\n");
}

#[test]
fn taking_the_files_side_replaces_the_editors_text() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "line\n");
    fx.ask(NotesRequest::OpenNote(note("a.md")));
    edit(&mut fx, "a.md", vec![TextEdit::replace(0..4, "mine")]);
    disk(&mut fx, "a.md", "theirs\n");
    let sent = fx.ask(NotesRequest::Resolve {
        note: note("a.md"),
        keep_mine: false,
    });
    assert!(matches!(
        sent.first(),
        Some(NotesUpdate::Changed {
            by: ChangeSource::Resolved,
            ..
        })
    ));
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("a.md"), "theirs\n");
}

#[test]
fn a_dated_note_is_renamed_from_its_first_line_when_saved() {
    let mut fx = Fixture::opened();
    fx.put("2026-12-09.md", "");
    fx.ask(NotesRequest::OpenNote(note("2026-12-09.md")));
    edit(
        &mut fx,
        "2026-12-09.md",
        vec![TextEdit::insert(0, "# Trip plan\n")],
    );
    let sent = fx.ask(NotesRequest::Flush);
    assert!(sent.contains(&NotesUpdate::Moved {
        from: note("2026-12-09.md"),
        to: note("Trip plan.md"),
    }));
    edit(
        &mut fx,
        "Trip plan.md",
        vec![TextEdit::insert(12, "day one\n")],
    );
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("Trip plan.md"), "# Trip plan\nday one\n");
}

#[test]
fn a_revision_can_be_put_back() {
    let mut fx = Fixture::opened();
    fx.put("a.md", "first\n");
    fx.ask(NotesRequest::OpenNote(note("a.md")));
    edit(&mut fx, "a.md", vec![TextEdit::replace(0..5, "saved")]);
    fx.ask(NotesRequest::Flush);
    edit(&mut fx, "a.md", vec![TextEdit::replace(0..5, "later")]);
    let sent = fx.ask(NotesRequest::Revisions(note("a.md")));
    let Some(NotesUpdate::SetRevisions { revisions, .. }) = sent.first() else {
        panic!("{sent:?}");
    };
    assert_eq!(revisions.len(), 1, "the save took one");
    let at_ms = revisions[0].at_ms;
    let sent = fx.ask(NotesRequest::RestoreRevision {
        note: note("a.md"),
        at_ms,
    });
    let restored = matches!(sent.first(), Some(NotesUpdate::Changed { by: ChangeSource::Revision, edits, .. }) if !edits.is_empty());
    assert!(restored, "{sent:?}");
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("a.md"), "saved\n");
    let sent = fx.ask(NotesRequest::Revisions(note("a.md")));
    let Some(NotesUpdate::SetRevisions { revisions, .. }) = sent.first() else {
        panic!("{sent:?}");
    };
    assert_eq!(revisions.len(), 2, "the text it replaced was kept");
}

#[test]
fn edits_to_a_note_not_open_are_refused() {
    let mut fx = Fixture::opened();
    let sent = fx.ask(NotesRequest::Edited {
        note: note("nope.md"),
        edits: vec![],
    });
    assert!(failed(&sent).is_some());
}
