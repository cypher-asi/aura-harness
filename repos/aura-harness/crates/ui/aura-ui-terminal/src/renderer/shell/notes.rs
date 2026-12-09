//! Notes on screen: the list of notes in the left panel, the note open
//! in the main panel.
//!
//! ```text
//! ┌──────────────┐ ┌──────────────────────────────────────┐
//! │ NOTES        │ │ Weekly plan · saved                  │
//! ├──────────────┤ ├──────────────────────────────────────┤
//! │ ⌕ Search     │ │ # Weekly plan                        │
//! │ RECENT       │ │ - [ ] call @ana about #budget        │
//! │ · Weekly plan│ │                                      │
//! │ ▾ notes      │ │                                      │
//! └──────────────┘ └──────────────────────────────────────┘
//! ```
//!
//! The list is the design system's shared rows, drawn as every panel
//! list is ([`super::draw_list`]); the note is a zui node tree painted
//! into the body's cells, as Dev's Features page is.

use super::super::panel_themes::PanelThemes;
use super::super::zui_form::{lay_out, lay_out_wide, paint_body};
use super::{draw_list, titled_panel};
use crate::app::notes::ime::{with_composing, NotesTyping};
use crate::app::notes::{NotesFocus, NotesRow, NotesState};
use crate::components::ListHeading;
use crate::components::{CellState, StatusIcon};
use crate::view::{ListItem, ListRow};
use crate::{App, Pane, Theme};
use aura_ui_widgets::zui_look;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::kit::{TextArea, TextAreaProps, TextAreaState};
use zui::style::Tokens;
use zui::{Component, Node, ViewCx};

/// Draw Notes in the left column `swarm` and the main column `main`;
/// returns the main panel's body.
pub(in crate::renderer) fn render(
    frame: &mut Frame,
    (swarm, main): (Option<Rect>, Rect),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
    app.set_panel_areas(crate::app::PanelAreas {
        swarm,
        chat: Some(main),
        ..crate::app::PanelAreas::default()
    });
    app.shell.notes.caret = None;
    let list = swarm.map_or_else(Vec::new, |swarm| {
        render_list(frame, swarm, app, &themes.left)
    });
    let (note, side) = if app.shell.notes.note.is_some() {
        super::sidekick::split(main)
    } else {
        (main, None)
    };
    app.shell.notes.side.area = side;
    let body = render_note(frame, note, app, &themes.main);
    if let Some(side) = side {
        super::sidekick::render(frame, side, app, &themes.main);
    }
    app.set_shell_rows(list, Vec::new());
    body
}

fn render_list(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) -> Vec<(Rect, usize)> {
    let Some(panel) = titled_panel(frame, (Pane::Agents, area), "NOTES", app, theme) else {
        return Vec::new();
    };
    let notes = &app.shell.notes;
    let rows = notes.rows();
    let picked = notes.row.min(rows.len().saturating_sub(1));
    let composing = app.notes_composing().map(|composing| composing.text.as_str());
    let list: Vec<ListRow> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| list_row((notes, composing), row, index == picked, theme))
        .collect();
    let search = rows.iter().position(|row| *row == NotesRow::Search);
    let drawn = draw_list(frame, panel, (list, picked), app, theme);
    if app.notes_typing() == Some(NotesTyping::Search) {
        let row = drawn.iter().find(|(_, index)| Some(*index) == search);
        app.shell.notes.caret = row.and_then(|(rect, _)| bar_cell(frame.buffer_mut(), *rect));
    }
    drawn
}

/// The cell of the `▏` a typed field ends with in `row`.
fn bar_cell(buffer: &Buffer, row: Rect) -> Option<Rect> {
    (row.x..row.right())
        .find(|&x| buffer.cell((x, row.y)).is_some_and(|cell| cell.symbol() == "▏"))
        .map(|x| Rect {
            x,
            y: row.y,
            width: 1,
            height: 1,
        })
}

/// `row` as a list row; `picked` lights it.
/// The search row shows `composing`, what an input method composes.
pub(crate) fn list_row(
    (notes, composing): (&NotesState, Option<&str>),
    row: &NotesRow,
    picked: bool,
    theme: &Theme,
) -> ListRow {
    let in_list = notes.focus == NotesFocus::List;
    let state = CellState::of(
        picked && (in_list || matches!(row, NotesRow::Search)),
        false,
    );
    let icon = |glyph: &str| StatusIcon::new(glyph, theme.colors.muted);
    let item = match row {
        NotesRow::Heading(label) => {
            return ListRow::Heading(ListHeading::plain(label.to_uppercase()))
        }
        NotesRow::Search => search_item((notes, composing), state, theme),
        NotesRow::Offer => ListItem::new(
            state,
            icon("?"),
            "Open textcat's notes here? Enter: yes · x: no",
        ),
        NotesRow::CreateNamed(name) => {
            ListItem::new(state, icon("+"), format!("New note “{name}”"))
        }
        NotesRow::Note { note, depth } => {
            deep(ListItem::new(state, icon("·"), note.path.stem()), *depth)
        }
        NotesRow::Hit { note, line } => {
            let mut item = ListItem::new(state, icon("·"), note.path.stem());
            item.detail = Some(line.clone());
            item
        }
        NotesRow::Root { name, open, .. } => {
            let mut item = ListItem::new(state, icon(if *open { "▾" } else { "▸" }), name.clone());
            item.heading = true;
            item
        }
        NotesRow::Folder { note, depth, open } => {
            let glyph = if *open { "▾" } else { "▸" };
            deep(
                ListItem::new(state, icon(glyph), note.path.file_name()),
                *depth,
            )
        }
        NotesRow::Entity(entity) => {
            let mut item = ListItem::new(state, icon(sigil(entity.key.kind)), entity.label.clone());
            item.detail = Some(format!("{} notes", entity.notes));
            item
        }
        NotesRow::Info(text) => ListItem::new(CellState::Normal, icon(""), text.clone()),
    };
    ListRow::Item(item)
}

fn deep(mut item: ListItem, depth: usize) -> ListItem {
    item.depth = depth;
    item
}

fn search_item(
    (notes, composing): (&NotesState, Option<&str>),
    state: CellState,
    theme: &Theme,
) -> ListItem {
    let typing = notes.focus == NotesFocus::Search;
    let typed = |text: &str| with_composing(text, composing);
    let name = match (&notes.focus, notes.query.is_empty()) {
        (NotesFocus::Field(field), _) => format!("{}▏", typed(&field.text)),
        (_, true) if !typing => "Search notes  /".to_owned(),
        _ if typing => format!("{}▏", typed(&notes.query)),
        _ => notes.query.clone(),
    };
    let state = if typing || matches!(notes.focus, NotesFocus::Field(_)) {
        CellState::Selected
    } else {
        state
    };
    ListItem::new(state, StatusIcon::new("⌕", theme.colors.muted), name)
}

const fn sigil(kind: aura_core_notes::EntityKind) -> &'static str {
    match kind {
        aura_core_notes::EntityKind::Person | aura_core_notes::EntityKind::Agent => "@",
        aura_core_notes::EntityKind::Topic => "#",
        aura_core_notes::EntityKind::File => "[",
    }
}

/// The main panel: the note's name and state over its text.
fn render_note(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) -> Rect {
    let title = note_title(&app.shell.notes);
    let Some((_, inner)) = titled_panel(frame, (Pane::Chat, area), &title, app, theme) else {
        return area;
    };
    if inner.width == 0 || inner.height == 0 {
        return inner;
    }
    let look = zui_look::theme(theme).extend(theme.name.clone(), &Tokens::new(), &editor_rules());
    let lines = note_lines(&app.shell.notes);
    let top = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .min(inner.height);
    let notice = Node::column()
        .fill_width()
        .children(lines.into_iter().map(Node::text));
    paint_body(
        frame.buffer_mut(),
        inner,
        &lay_out(&notice, &look, usize::from(inner.width), 0),
        theme,
    );
    let editor = Rect {
        y: inner.y + top,
        height: inner.height - top,
        ..inner
    };
    app.shell.notes.editor_area = (editor.height > 0).then_some(editor);
    let Some(open) = app.shell.notes.note.as_ref().filter(|_| editor.height > 0) else {
        return inner;
    };
    let props = open.props(editor);
    let mode = app.shell.notes.settings.editor.markdown_mode;
    let composing = (app.notes_typing() == Some(NotesTyping::Editor))
        .then(|| app.notes_composing())
        .flatten();
    let mut composed = composing.map(|composing| open.composed(composing, mode, &props));
    let (state, props) = match &composed {
        Some(composed) => (&composed.editor, &composed.props),
        None => (&open.editor, &props),
    };
    let node = TextArea::view(props, state, &ViewCx::new(Instant::now(), &look));
    let caret = caret_cell(state, props, editor);
    paint_body(
        frame.buffer_mut(),
        editor,
        &lay_out_wide(&node, &look, usize::from(editor.width)),
        theme,
    );
    if let Some(composed) = composed.as_mut() {
        underline(frame.buffer_mut(), editor, &composed.cells());
    }
    if app.notes_typing() == Some(NotesTyping::Editor) {
        app.shell.notes.caret = caret;
    }
    inner
}

/// The screen cell of `state`'s caret in the editor drawn at `editor`,
/// when it shows.
fn caret_cell(state: &TextAreaState, props: &TextAreaProps, editor: Rect) -> Option<Rect> {
    let (row, column) = state.caret_cell(props)?;
    let row = u16::try_from(row.checked_sub(state.scroll)?).ok()?;
    let column = u16::try_from(column).ok()?.min(editor.width.saturating_sub(1));
    (row < editor.height).then_some(Rect {
        x: editor.x + column,
        y: editor.y + row,
        width: 1,
        height: 1,
    })
}

/// Underline `cells` (rows and columns from `area`'s top-left) of
/// `buffer`: text an input method composes.
fn underline(buffer: &mut Buffer, area: Rect, cells: &[(usize, std::ops::Range<usize>)]) {
    for (row, columns) in cells {
        let Ok(row) = u16::try_from(*row) else {
            continue;
        };
        if row >= area.height {
            continue;
        }
        for column in columns.clone() {
            let Ok(column) = u16::try_from(column) else {
                break;
            };
            if column >= area.width {
                break;
            }
            if let Some(cell) = buffer.cell_mut((area.x + column, area.y + row)) {
                cell.modifier.insert(Modifier::UNDERLINED);
            }
        }
    }
}

fn editor_rules() -> zui::style::StyleSheet {
    let mut sheet = zui::kit::text_area::rules();
    sheet.extend(&crate::app::notes::preview::rules());
    sheet
}

/// The title bar: the note's name and whether it is saved.
#[must_use]
pub(crate) fn note_title(notes: &NotesState) -> String {
    let Some(open) = &notes.note else {
        return "NOTES".to_owned();
    };
    let state = if open.removed {
        "deleted on disk"
    } else if open.conflict.is_some() {
        "changed on disk"
    } else if open.view.meta.read_only {
        "read-only"
    } else if open.saved {
        "saved"
    } else {
        "editing"
    };
    format!("{} · {state}", open.view.note.path.stem())
}

/// The lines over the editor: a failure, a conflict's choice, an
/// entity's backlinks, or what to do with no note open.
#[must_use]
pub(crate) fn note_lines(notes: &NotesState) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(failure) = &notes.failure {
        lines.push(format!("! {failure}"));
    }
    if let Some(detail) = &notes.entity {
        lines.push(format!(
            "{} {}",
            detail.key.kind.as_str(),
            detail.key.canonical
        ));
        lines.extend(
            detail
                .backlinks
                .iter()
                .map(|link| format!("  {}:{}", link.note, link.line + 1)),
        );
        return lines;
    }
    match &notes.note {
        None => lines.push("Pick a note on the left, or press n for a new one.".to_owned()),
        Some(open) if open.conflict.is_some() => {
            lines.push("Changed on disk too: K keeps yours, T takes the file's.".to_owned());
        }
        Some(_) => {}
    }
    lines
}
