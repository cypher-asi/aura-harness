//! The sidekick column right of the note in Notes: the chat with the
//! note's sidekick (the agent on screen, its conversation drawn as the
//! Chat panel draws it, with Notes' own line to type in under it), or
//! the note's DETAILS.

use super::super::chat_panel::render_chat_panel;
use super::super::zui_form::{lay_out, paint_body};
use super::titled_panel;
use crate::app::notes::sidekick::SideTab;
use crate::app::notes::{NotesFocus, NotesState};
use crate::{App, Pane, Theme};
use aura_core_notes::limits::ATTACH_LIMIT_BYTES;
use aura_core_notes::markdown::outline;
use aura_ui_widgets::zui_look;
use ratatui::{layout::Rect, Frame};
use zui::Node;

/// Narrowest main column that gets a sidekick column beside the note.
pub(super) const MIN_WIDTH: u16 = 70;
/// Rows of the line typed to the sidekick, and its hint.
const LINE_ROWS: u16 = 3;

/// Split `main` into the note's part and the sidekick column's, when it
/// is wide enough.
pub(super) fn split(main: Rect) -> (Rect, Option<Rect>) {
    if main.width < MIN_WIDTH {
        return (main, None);
    }
    let side = (main.width * 38 / 100).max(28);
    let note = Rect {
        width: main.width - side - 1,
        ..main
    };
    let column = Rect {
        x: note.right() + 1,
        width: side,
        ..main
    };
    (note, Some(column))
}

/// Draw the column in `area`.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let notes = &app.shell.notes;
    let chat_shown = notes.side.tab == SideTab::Sidekick
        && notes.side.chat.is_some()
        && notes.side.chat.as_deref() == Some(app.active_agent_id.as_str());
    if chat_shown && area.height > LINE_ROWS + 4 {
        let chat = Rect {
            height: area.height - LINE_ROWS,
            ..area
        };
        render_chat_panel(frame, chat, app, theme);
        let line = Rect {
            y: chat.bottom(),
            height: LINE_ROWS,
            ..area
        };
        paint_lines(frame, line, &line_rows(&app.shell.notes), theme);
        return;
    }
    let title = match notes.side.tab {
        SideTab::Sidekick => "SIDEKICK",
        SideTab::Details => "DETAILS",
    };
    let lines = match notes.side.tab {
        SideTab::Sidekick => sidekick_rows(notes),
        SideTab::Details => detail_rows(notes),
    };
    if let Some((_, inner)) = titled_panel(frame, (Pane::Chat, area), title, app, theme) {
        paint_lines(frame, inner, &lines, theme);
    }
}

fn paint_lines(frame: &mut Frame, area: Rect, lines: &[String], theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let look = zui_look::theme(theme);
    let node = Node::column()
        .fill_width()
        .children(lines.iter().cloned().map(Node::text));
    paint_body(
        frame.buffer_mut(),
        area,
        &lay_out(&node, &look, usize::from(area.width), 0),
        theme,
    );
}

/// The line typed to the sidekick and what it carries.
#[must_use]
pub(crate) fn line_rows(notes: &NotesState) -> Vec<String> {
    let typing = notes.focus == NotesFocus::Sidekick;
    let caret = if typing { "▏" } else { "" };
    let attached = notes
        .note
        .as_ref()
        .filter(|_| notes.side.attach)
        .map(|open| format!("📎 {}  ", open.view.note.path.file_name()))
        .unwrap_or_default();
    let edit = notes.note.as_ref().map_or("", |open| {
        if open.view.edit_switch {
            "may edit"
        } else {
            "read only"
        }
    });
    vec![
        format!("› {attached}{}{caret}", notes.side.line),
        format!("Enter sends · Ctrl+T attach · Ctrl+E {edit} · Esc note"),
    ]
}

/// The column with no chat on screen.
#[must_use]
pub(crate) fn sidekick_rows(notes: &NotesState) -> Vec<String> {
    let Some(open) = &notes.note else {
        return vec!["Open a note to talk about it.".to_owned()];
    };
    let mut rows = vec![if notes.side.awaiting {
        "Starting a chat…".to_owned()
    } else {
        "Ctrl+K: chat about this note".to_owned()
    }];
    let edit = if open.view.edit_switch { "on" } else { "off" };
    rows.push(format!("Let the sidekick edit this note: {edit} (Ctrl+E)"));
    if !open.view.chats.is_empty() {
        rows.push(format!("{} chat(s) about this note", open.view.chats.len()));
    }
    if !open.view.archived_chats.is_empty() {
        rows.push(String::new());
        rows.push("FROM TEXTCAT".to_owned());
        rows.extend(
            open.view
                .archived_chats
                .iter()
                .map(|chat| format!("· {}", chat.title)),
        );
    }
    rows
}

/// DETAILS: the note's file, the sidekick's switch and its outline.
#[must_use]
pub(crate) fn detail_rows(notes: &NotesState) -> Vec<String> {
    let Some(open) = &notes.note else {
        return vec!["No note open.".to_owned()];
    };
    let meta = &open.view.meta;
    let ending = match meta.line_ending {
        aura_core_notes::LineEnding::Lf => "LF",
        aura_core_notes::LineEnding::CrLf => "CRLF",
    };
    let mut rows = vec![
        open.view.note.to_string(),
        format!(
            "{} bytes · {ending}{}",
            open.editor.text().len(),
            if meta.read_only { " · read-only" } else { "" }
        ),
        format!(
            "Sidekick may edit: {}",
            if open.view.edit_switch { "yes" } else { "no" }
        ),
    ];
    if open.editor.text().len() > ATTACH_LIMIT_BYTES {
        rows.push(format!(
            "Attached notes are cut at {} KiB",
            ATTACH_LIMIT_BYTES / 1024
        ));
    }
    rows.extend(revision_rows(notes));
    rows.extend(outline_rows(open.editor.text()));
    rows
}

fn revision_rows(notes: &NotesState) -> Vec<String> {
    let revisions = &notes.side.revisions;
    if revisions.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![
        String::new(),
        format!(
            "REVISIONS ({}) · Ctrl+R puts the newest back",
            revisions.len()
        ),
    ];
    rows.extend(
        revisions
            .iter()
            .take(5)
            .map(|r| format!("· {:?} · {} bytes", r.reason, r.byte_len)),
    );
    rows
}

fn outline_rows(text: &str) -> Vec<String> {
    let headings = outline(text);
    if headings.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![String::new(), "OUTLINE".to_owned()];
    rows.extend(headings.iter().map(|h| {
        format!(
            "{}{}",
            "  ".repeat(usize::from(h.level.saturating_sub(1))),
            h.title
        )
    }));
    rows
}
