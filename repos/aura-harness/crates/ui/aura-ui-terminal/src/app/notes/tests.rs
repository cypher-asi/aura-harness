//! Notes in the terminal: what is asked and when, the list's rows from
//! what the service sends, the keys, and the screen.

use super::keys::parse_place;
use super::*;
use crate::app::shell::ShellApp;
use crate::app::tests_support::{app_with_agents, screen};
use aura_core_notes::listing::TreeEntry;
use aura_core_notes::{FileMeta, LineEnding, TextEdit};
use aura_ui::events::ChangeSource;
use aura_ui::UiCommand;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc::Receiver;

fn requests(rx: &mut Receiver<UiEvent>) -> Vec<NotesRequest> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::Notes(request) => Some(request),
            _ => None,
        })
        .collect()
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

fn root() -> RootId {
    RootId::new("notes").unwrap()
}

fn note(path: &str) -> NoteRef {
    NoteRef::new(root(), NotePath::new(path).unwrap())
}

fn entry(path: &str, folder: bool) -> TreeEntry {
    let path = NotePath::new(path).unwrap();
    TreeEntry {
        kind: (!folder).then(|| aura_core_notes::FileKind::detect(&path, b"")),
        path,
        folder,
        modified_ms: 0,
        byte_len: 0,
    }
}

/// Notes on screen with one root holding `Plan.md` and folder `work`.
fn with_notes() -> (App, Receiver<UiEvent>) {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Notes);
    requests(&mut rx);
    let send = |app: &mut App, update| app.process_command(UiCommand::Notes(update));
    send(
        &mut app,
        NotesUpdate::SetRoots(vec![RootView {
            id: root(),
            name: "My notes".into(),
            dir: "/n".into(),
        }]),
    );
    send(
        &mut app,
        NotesUpdate::Folder {
            root: root(),
            folder: None,
            entries: vec![entry("work", true), entry("Plan.md", false)],
        },
    );
    (app, rx)
}

fn opened(text: &str) -> NotesUpdate {
    let path = NotePath::new("Plan.md").unwrap();
    NotesUpdate::Opened(Box::new(OpenedNoteView {
        note: note("Plan.md"),
        meta: FileMeta::of(path, text.as_bytes(), true),
        body: FileBody::Text { text: text.into() },
        edit_switch: false,
        chats: Vec::new(),
        archived_chats: Vec::new(),
    }))
}

#[test]
fn coming_to_notes_asks_once_and_leaving_saves() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Notes);
    assert_eq!(requests(&mut rx), [NotesRequest::Open]);
    app.switch_shell_app(ShellApp::Home);
    assert_eq!(requests(&mut rx), [NotesRequest::Flush]);
    app.switch_shell_app(ShellApp::Notes);
    assert!(requests(&mut rx).is_empty(), "asked once");
}

#[test]
fn notes_sits_right_of_home_in_the_dock() {
    assert_eq!(ShellApp::ALL[0], ShellApp::Home);
    assert_eq!(ShellApp::ALL[1], ShellApp::Notes);
    assert_eq!(ShellApp::Notes.label(), "NOTES");
}

#[test]
fn a_root_asks_for_its_folder_and_lists_folders_then_notes() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Notes);
    requests(&mut rx);
    app.process_command(UiCommand::Notes(NotesUpdate::SetRoots(vec![RootView {
        id: root(),
        name: "My notes".into(),
        dir: "/n".into(),
    }])));
    assert!(requests(&mut rx).contains(&NotesRequest::ListFolder {
        root: root(),
        folder: None
    }));
    let (app, _) = with_notes();
    let rows = app.shell.notes.rows();
    assert_eq!(
        rows,
        [
            NotesRow::Search,
            NotesRow::Root {
                id: root(),
                name: "My notes".into(),
                open: true
            },
            NotesRow::Folder {
                note: note("work"),
                depth: 1,
                open: false
            },
            NotesRow::Note {
                note: note("Plan.md"),
                depth: 1
            },
        ]
    );
}

#[test]
fn enter_opens_a_note_and_its_text_shows() {
    let (mut app, mut rx) = with_notes();
    app.shell.notes.row = 3;
    app.notes_key(key(KeyCode::Enter));
    assert!(requests(&mut rx).contains(&NotesRequest::OpenNote(note("Plan.md"))));
    app.process_command(UiCommand::Notes(opened("# Plan\n- [ ] call @ana\n")));
    let drawn = screen(&mut app);
    assert!(drawn.contains("PLAN · SAVED"), "{drawn}");
    assert!(drawn.contains("- [ ] call @ana"), "{drawn}");
    assert!(drawn.contains("My notes"), "{drawn}");
}

#[test]
fn a_change_from_the_session_lands_in_the_open_text() {
    let (mut app, _rx) = with_notes();
    app.process_command(UiCommand::Notes(opened("- a\n- b\n")));
    app.process_command(UiCommand::Notes(NotesUpdate::Changed {
        note: note("Plan.md"),
        edits: vec![TextEdit::replace(4..7, "- B")],
        by: ChangeSource::Sidekick,
    }));
    assert_eq!(app.shell.notes.note.as_ref().unwrap().text, "- a\n- B\n");
    let meta = &app.shell.notes.note.as_ref().unwrap().view.meta;
    assert_eq!(meta.line_ending, LineEnding::Lf);
}

#[test]
fn folders_open_and_fold_and_ask_for_their_entries() {
    let (mut app, mut rx) = with_notes();
    app.shell.notes.row = 2;
    app.notes_key(key(KeyCode::Enter));
    let folder = NotePath::new("work").unwrap();
    assert!(requests(&mut rx).contains(&NotesRequest::ListFolder {
        root: root(),
        folder: Some(folder)
    }));
    assert!(matches!(
        app.shell.notes.rows()[2],
        NotesRow::Folder { open: true, .. }
    ));
    app.notes_key(key(KeyCode::Left));
    assert!(matches!(
        app.shell.notes.rows()[2],
        NotesRow::Folder { open: false, .. }
    ));
}

#[test]
fn n_makes_a_note_in_the_picked_folder_and_r_renames() {
    let (mut app, mut rx) = with_notes();
    app.shell.notes.row = 2;
    app.notes_key(key(KeyCode::Char('n')));
    let folder = Some(NotePath::new("work").unwrap());
    assert!(requests(&mut rx).contains(&NotesRequest::Create {
        root: root(),
        folder,
        name: None
    }));
    app.shell.notes.row = 3;
    app.notes_key(key(KeyCode::Char('r')));
    for _ in 0.."Plan.md".len() {
        app.notes_key(key(KeyCode::Backspace));
    }
    for c in "Ideas.md".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    app.notes_key(key(KeyCode::Enter));
    assert!(requests(&mut rx).contains(&NotesRequest::Rename {
        note: note("Plan.md"),
        name: "Ideas.md".into()
    }));
}

#[test]
fn delete_trashes_and_z_brings_it_back() {
    let (mut app, mut rx) = with_notes();
    app.shell.notes.row = 3;
    app.notes_key(key(KeyCode::Delete));
    assert!(requests(&mut rx).contains(&NotesRequest::Trash(note("Plan.md"))));
    app.process_command(UiCommand::Notes(NotesUpdate::SetTrash(vec![
        aura_core_notes::listing::TrashEntry {
            id: "t1".into(),
            from: note("Plan.md"),
            folder: false,
            trashed_ms: 1,
        },
    ])));
    app.notes_key(key(KeyCode::Char('z')));
    assert!(requests(&mut rx).contains(&NotesRequest::Restore("t1".into())));
}

#[test]
fn search_sends_the_query_and_shows_what_was_found() {
    let (mut app, mut rx) = with_notes();
    app.notes_key(key(KeyCode::Char('/')));
    for c in "plan".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    app.notes_key(key(KeyCode::Enter));
    assert!(requests(&mut rx).contains(&NotesRequest::Search("plan".into())));
    let found = aura_ui::events::NotesSearch {
        query: "plan".into(),
        names: vec![note("Plan.md")],
        ..Default::default()
    };
    app.process_command(UiCommand::Notes(NotesUpdate::Search(Box::new(found))));
    let rows = app.shell.notes.rows();
    assert_eq!(rows[1], NotesRow::CreateNamed("plan".into()));
    assert!(rows.contains(&NotesRow::Note {
        note: note("Plan.md"),
        depth: 0
    }));
    app.notes_key(key(KeyCode::Char('/')));
    app.notes_key(key(KeyCode::Esc));
    assert!(app.shell.notes.search.is_none());
}

#[test]
fn places_read_as_root_and_folder() {
    assert_eq!(parse_place("notes:"), Some((root(), None)));
    assert_eq!(
        parse_place("notes:a/b"),
        Some((root(), Some(NotePath::new("a/b").unwrap())))
    );
    assert_eq!(parse_place("nope"), None);
}

#[test]
fn the_offer_and_a_conflict_are_answered_by_key() {
    let (mut app, mut rx) = with_notes();
    app.process_command(UiCommand::Notes(NotesUpdate::TextcatOffer {
        roots: vec!["/t".into()],
    }));
    assert_eq!(app.shell.notes.rows(), [NotesRow::Search, NotesRow::Offer]);
    app.shell.notes.row = 1;
    app.notes_key(key(KeyCode::Enter));
    assert!(requests(&mut rx).contains(&NotesRequest::TextcatOffer { accept: true }));
    app.process_command(UiCommand::Notes(opened("a\n")));
    app.process_command(UiCommand::Notes(NotesUpdate::Conflict {
        note: note("Plan.md"),
        theirs: "b\n".into(),
    }));
    app.shell.notes.focus = NotesFocus::Editor;
    app.notes_key(key(KeyCode::Char('T')));
    assert!(requests(&mut rx).contains(&NotesRequest::Resolve {
        note: note("Plan.md"),
        keep_mine: false
    }));
}
