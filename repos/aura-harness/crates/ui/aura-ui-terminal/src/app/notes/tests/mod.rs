//! Notes in the terminal: what is asked and when, the list's rows from
//! what the service sends, the keys, and the screen.

mod drag;
mod ime;
mod polish;
mod sidekick;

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
    assert!(drawn.contains("☐ call @ana"), "live preview:\n{drawn}");
    assert!(!drawn.contains("# Plan"), "{drawn}");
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
    assert_eq!(app.shell.notes.note.as_ref().unwrap().text(), "- a\n- B\n");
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

/// Notes with `Plan.md` holding `text` open in the editor.
fn editing(text: &str) -> (App, Receiver<UiEvent>) {
    let (mut app, mut rx) = with_notes();
    app.process_command(UiCommand::Notes(opened(text)));
    app.shell.notes.focus = NotesFocus::Editor;
    screen(&mut app);
    requests(&mut rx);
    (app, rx)
}

fn edits(rx: &mut Receiver<UiEvent>) -> Vec<Vec<TextEdit>> {
    requests(rx)
        .into_iter()
        .filter_map(|request| match request {
            NotesRequest::Edited { edits, .. } => Some(edits),
            _ => None,
        })
        .collect()
}

fn note_text(app: &App) -> &str {
    app.shell.notes.note.as_ref().unwrap().text()
}

#[test]
fn typing_edits_the_note_and_sends_each_edit() {
    let (mut app, mut rx) = editing("");
    for c in "hi".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    assert_eq!(note_text(&app), "hi");
    assert_eq!(edits(&mut rx).len(), 2);
    assert!(screen(&mut app).contains("PLAN · EDITING"));
}

#[test]
fn enter_continues_a_list_and_ctrl_b_bolds() {
    let (mut app, mut rx) = editing("- a");
    app.notes_key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    app.notes_key(key(KeyCode::Enter));
    assert_eq!(note_text(&app), "- a\n- ");
    app.notes_key(key(KeyCode::Char('b')));
    app.notes_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    app.notes_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
    assert_eq!(note_text(&app), "- a\n- **b**");
    assert_eq!(edits(&mut rx).len(), 3);
}

#[test]
fn a_click_on_a_tasks_box_ticks_it() {
    let (mut app, mut rx) = editing("- [ ] call");
    let area = app.shell.notes.editor_area.unwrap();
    let down = crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left);
    assert!(app.note_mouse(down, area.x, area.y));
    assert_eq!(note_text(&app), "- [x] call");
    assert_eq!(edits(&mut rx), [vec![TextEdit::replace(3..4, "x")]]);
}

#[test]
fn ctrl_shift_m_shows_the_markdown_source() {
    let (mut app, mut rx) = editing("## Plan");
    assert!(!screen(&mut app).contains("## Plan"));
    app.notes_key(KeyEvent::new(
        KeyCode::Char('M'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    let drawn = screen(&mut app);
    assert!(drawn.contains("## Plan"), "{drawn}");
    assert!(requests(&mut rx)
        .iter()
        .any(|r| matches!(r, NotesRequest::SetSettings(_))));
}

fn events(rx: &mut Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

#[test]
fn ctrl_k_starts_a_chat_puts_it_on_screen_and_sends_with_the_note() {
    let (mut app, mut rx) = editing("# Plan\n- a\n");
    let home = app.active_agent_id.clone();
    app.notes_key(ctrl('k'));
    assert!(requests(&mut rx).contains(&NotesRequest::NewChat(note("Plan.md"))));
    let agent = "ab".repeat(32);
    app.process_command(UiCommand::Notes(NotesUpdate::ChatStarted {
        note: note("Plan.md"),
        agent: agent.clone(),
    }));
    assert!(events(&mut rx)
        .iter()
        .any(|e| matches!(e, UiEvent::SelectAgent(id) if *id == agent)));
    app.cmd_set_active_agent(&agent);
    assert_eq!(app.active_agent_id, agent);
    events(&mut rx);
    app.notes_key(ctrl('t'));
    for c in "tidy".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    app.notes_key(key(KeyCode::Enter));
    let sent = events(&mut rx).into_iter().find_map(|event| match event {
        UiEvent::UserMessage { agent_id, text, .. } => Some((agent_id, text)),
        _ => None,
    });
    let (to, text) = sent.expect("the message went out");
    assert_eq!(to, agent);
    assert!(
        text.starts_with("<file name=\"Plan.md\">\n# Plan\n- a\n</file>"),
        "{text}"
    );
    assert!(text.ends_with("tidy"));
    app.switch_shell_app(ShellApp::Home);
    let back = events(&mut rx)
        .iter()
        .any(|e| matches!(e, UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if *id == home));
    assert!(
        back || app.active_agent_id == home,
        "Home gets its agent back"
    );
}

#[test]
fn ctrl_d_shows_the_notes_details_and_outline() {
    let (mut app, mut rx) = editing("# Plan\n## Steps\n");
    app.notes_key(ctrl('d'));
    assert!(requests(&mut rx).contains(&NotesRequest::Revisions(note("Plan.md"))));
    app.process_command(UiCommand::Notes(NotesUpdate::SetRevisions {
        note: note("Plan.md"),
        revisions: vec![aura_core_notes::listing::Revision {
            at_ms: 5,
            hash: "h".into(),
            byte_len: 3,
            reason: aura_core_notes::listing::RevisionReason::SidekickEdit,
        }],
    }));
    app.notes_key(ctrl('r'));
    assert!(requests(&mut rx).contains(&NotesRequest::RestoreRevision {
        note: note("Plan.md"),
        at_ms: 5
    }));
    let drawn = screen(&mut app);
    assert!(drawn.contains("DETAILS"), "{drawn}");
    assert!(drawn.contains("OUTLINE"), "{drawn}");
    assert!(drawn.contains("  Steps"), "{drawn}");
}

#[test]
fn e_flips_the_edit_switch_from_the_list() {
    let (mut app, mut rx) = with_notes();
    app.process_command(UiCommand::Notes(opened("x")));
    app.shell.notes.focus = NotesFocus::List;
    app.notes_key(key(KeyCode::Char('e')));
    assert!(requests(&mut rx).contains(&NotesRequest::SetEditSwitch {
        note: note("Plan.md"),
        on: true
    }));
}

/// Typing into a 1 MiB note: what a keystroke costs (the edit, the
/// Markdown laid over the text again, and a frame). Run with
/// `--ignored --nocapture` to see it.
#[test]
#[ignore = "a measurement, not a check"]
fn typing_in_a_one_mebibyte_note() {
    let text: String = (0..20_000)
        .map(|n| format!("- [ ] task {n} for **@ana** #plan\n"))
        .collect();
    let (mut app, _rx) = editing(&text);
    let started = std::time::Instant::now();
    for c in "typing".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    println!(
        "{} bytes: {:?} a keystroke",
        text.len(),
        started.elapsed() / 6
    );
    let started = std::time::Instant::now();
    screen(&mut app);
    println!("a frame: {:?}", started.elapsed());
}
