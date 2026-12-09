//! Drag to move in the list: press a note or folder, drag it onto a
//! folder or a root (or a note, for that note's folder) and let go to
//! move it there (`NotesRequest::Move`). The row it would land in is
//! lit while it is held over it. A press that doesn't move works the row
//! on release, as a click does; Esc, or letting go anywhere else, drops
//! the drag.

use super::rows::NotesRow;
use super::{App, NotesFocus};
use crate::app::shell::ShellApp;
use aura_core_notes::{NotePath, NoteRef, RootId};
use aura_ui::events::NotesRequest;
use crossterm::event::{MouseButton, MouseEventKind};

/// A note or folder being dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListDrag {
    /// What is dragged
    pub(crate) note: NoteRef,
    /// Its row, where the press was
    pub(crate) from: usize,
    /// The row under the pointer
    pub(crate) over: usize,
}

impl ListDrag {
    /// Whether the pointer left the row it pressed.
    pub(crate) const fn moved(&self) -> bool {
        self.over != self.from
    }
}

/// Where `note` goes when dropped on `target`: a root's top, a folder,
/// or a note's folder; `None` where it can't go: onto itself, into
/// itself, or where it already is.
#[must_use]
pub(crate) fn drop_place(note: &NoteRef, target: &NotesRow) -> Option<(RootId, Option<NotePath>)> {
    let (root, folder) = match target {
        NotesRow::Root { id, .. } => (id.clone(), None),
        NotesRow::Folder { note: folder, .. } => (folder.root.clone(), Some(folder.path.clone())),
        NotesRow::Note { note: other, .. } | NotesRow::Hit { note: other, .. } => {
            (other.root.clone(), other.path.parent())
        }
        _ => return None,
    };
    if root == note.root {
        let into_itself = folder.as_ref().is_some_and(|f| f.starts_with(&note.path));
        if into_itself || folder == note.path.parent() {
            return None;
        }
    }
    Some((root, folder))
}

/// The note or folder a row lets you drag.
fn draggable(row: &NotesRow) -> Option<&NoteRef> {
    match row {
        NotesRow::Note { note, .. } | NotesRow::Folder { note, .. } | NotesRow::Hit { note, .. } => {
            Some(note)
        }
        _ => None,
    }
}

impl App {
    /// The pointer on list row `index` (or off every row) while Notes is
    /// in front: whether a drag took it.
    pub(crate) fn notes_list_drag(&mut self, kind: MouseEventKind, index: Option<usize>) -> bool {
        if self.shell.app != ShellApp::Notes {
            return false;
        }
        match kind {
            MouseEventKind::Down(MouseButton::Left) => self.press_notes_row(index),
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(drag) = self.shell.notes.drag.as_mut() else {
                    return false;
                };
                if let Some(index) = index {
                    drag.over = index;
                }
                self.request_redraw();
                true
            }
            MouseEventKind::Up(MouseButton::Left) => self.let_go_of_row(index),
            _ => false,
        }
    }

    /// A press on row `index`: a note or folder is picked and held.
    fn press_notes_row(&mut self, index: Option<usize>) -> bool {
        let Some(index) = index else {
            return false;
        };
        let rows = self.shell.notes.rows();
        let Some(note) = rows.get(index).and_then(draggable).cloned() else {
            return false;
        };
        let notes = &mut self.shell.notes;
        notes.row = index;
        notes.focus = NotesFocus::List;
        notes.drag = Some(ListDrag {
            note,
            from: index,
            over: index,
        });
        self.request_redraw();
        true
    }

    /// Letting go over row `index`: a drag that moved drops there; one
    /// that didn't works its row, as a click.
    fn let_go_of_row(&mut self, index: Option<usize>) -> bool {
        let Some(drag) = self.shell.notes.drag.take() else {
            return false;
        };
        self.request_redraw();
        if !drag.moved() {
            self.click_notes_row(drag.from);
            return true;
        }
        let rows = self.shell.notes.rows();
        let target = index.filter(|&i| i == drag.over).and_then(|i| rows.get(i));
        if let Some((root, folder)) = target.and_then(|row| drop_place(&drag.note, row)) {
            self.notes_request(NotesRequest::Move {
                note: drag.note,
                root,
                folder,
            });
        }
        true
    }

    /// The row a drag would drop into, to light it.
    pub(crate) fn notes_drop_row(&self) -> Option<usize> {
        let drag = self.shell.notes.drag.as_ref().filter(|drag| drag.moved())?;
        let rows = self.shell.notes.rows();
        let target = rows.get(drag.over)?;
        drop_place(&drag.note, target).map(|_| drag.over)
    }
}
