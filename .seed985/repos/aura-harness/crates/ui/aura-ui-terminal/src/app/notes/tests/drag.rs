//! Drag to move in the list.

use super::*;
use crate::app::notes::drag::drop_place;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

fn row_cell(app: &App, index: usize) -> (u16, u16) {
    let (rect, _) = app
        .shell
        .areas
        .list
        .iter()
        .find(|(_, i)| *i == index)
        .copied()
        .expect("the row is drawn");
    (rect.x + 4, rect.y)
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

const PLAN: usize = 3;
const WORK: usize = 2;
const ROOT: usize = 1;

fn drag(app: &mut App, from: usize, to: usize) -> String {
    screen(app);
    let (start, end) = (row_cell(app, from), row_cell(app, to));
    mouse(app, MouseEventKind::Down(MouseButton::Left), start);
    mouse(app, MouseEventKind::Drag(MouseButton::Left), end);
    let shown = screen(app);
    mouse(app, MouseEventKind::Up(MouseButton::Left), end);
    shown
}

fn moves(rx: &mut Receiver<UiEvent>) -> Vec<NotesRequest> {
    requests(rx)
        .into_iter()
        .filter(|r| matches!(r, NotesRequest::Move { .. }))
        .collect()
}

#[test]
fn dragging_a_note_onto_a_folder_moves_it_there() {
    let (mut app, mut rx) = with_notes();
    requests(&mut rx);
    let shown = drag(&mut app, PLAN, WORK);
    assert!(shown.contains("move here"), "the folder is lit: {shown}");
    let asked = requests(&mut rx);
    assert!(asked.contains(&NotesRequest::Move {
        note: note("Plan.md"),
        root: root(),
        folder: Some(NotePath::new("work").unwrap()),
    }));
    assert!(
        !asked.iter().any(|r| matches!(r, NotesRequest::OpenNote(_))),
        "a drag opens nothing"
    );
    assert!(!screen(&mut app).contains("move here"), "the light goes");
}

#[test]
fn a_press_that_does_not_move_opens_the_note_on_release() {
    let (mut app, mut rx) = with_notes();
    screen(&mut app);
    requests(&mut rx);
    let at = row_cell(&app, PLAN);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    assert!(requests(&mut rx).is_empty(), "not yet");
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert!(requests(&mut rx).contains(&NotesRequest::OpenNote(note("Plan.md"))));
}

#[test]
fn dropping_where_it_already_is_or_into_itself_does_nothing() {
    let (mut app, mut rx) = with_notes();
    requests(&mut rx);
    drag(&mut app, PLAN, ROOT);
    assert!(moves(&mut rx).is_empty(), "already at the root's top");
    drag(&mut app, WORK, WORK);
    assert!(moves(&mut rx).is_empty());
}

#[test]
fn esc_drops_a_drag() {
    let (mut app, mut rx) = with_notes();
    screen(&mut app);
    requests(&mut rx);
    let (plan, work) = (row_cell(&app, PLAN), row_cell(&app, WORK));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), plan);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), work);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.shell.app, ShellApp::Notes, "Esc only dropped the drag");
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), work);
    assert!(moves(&mut rx).is_empty());
}

#[test]
fn where_a_drop_lands() {
    let folder = |path: &str| NotesRow::Folder {
        note: note(path),
        depth: 1,
        open: true,
    };
    let at_root = NotesRow::Root {
        id: root(),
        name: "My notes".into(),
        open: true,
    };
    let path = |p: &str| Some(NotePath::new(p).unwrap());
    let cases = [
        (note("a/x.md"), folder("b"), Some((root(), path("b")))),
        (note("a/x.md"), at_root.clone(), Some((root(), None))),
        (note("x.md"), at_root, None),
        (note("a"), folder("a/b"), None),
        (note("a"), folder("a"), None),
        (
            note("a/x.md"),
            NotesRow::Note {
                note: note("c/y.md"),
                depth: 2,
            },
            Some((root(), path("c"))),
        ),
        (note("a/x.md"), NotesRow::Search, None),
    ];
    for (dragged, target, want) in cases {
        assert_eq!(
            drop_place(&dragged, &target),
            want,
            "{dragged} on {target:?}"
        );
    }
}
