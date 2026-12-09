//! The note's editor in the main panel: the kit's `TextArea` painted
//! into cells, with what an input method composes set in at the caret
//! (`app/notes/ime.rs`).

use super::super::zui_form::{lay_out_wide, paint_body};
use crate::app::notes::ime::NotesTyping;
use crate::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::kit::{TextArea, TextAreaProps, TextAreaState};
use zui::{Component, ViewCx};

/// Draw the note open in `editor`, with `look`, and note its caret.
pub(super) fn render(
    frame: &mut Frame,
    editor: Rect,
    app: &mut App,
    (look, theme): (&zui::Theme, &Theme),
) {
    let Some(open) = app.shell.notes.note.as_ref() else {
        return;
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
    let node = TextArea::view(props, state, &ViewCx::new(Instant::now(), look));
    let caret = caret_cell(state, props, editor);
    paint_body(
        frame.buffer_mut(),
        editor,
        &lay_out_wide(&node, look, usize::from(editor.width)),
        theme,
    );
    if let Some(composed) = composed.as_mut() {
        underline(frame.buffer_mut(), editor, &composed.cells());
    }
    if app.notes_typing() == Some(NotesTyping::Editor) {
        app.shell.notes.caret = caret;
    }
}

/// The screen cell of `state`'s caret in the editor drawn at `editor`,
/// when it shows.
fn caret_cell(state: &TextAreaState, props: &TextAreaProps, editor: Rect) -> Option<Rect> {
    let (row, column) = state.caret_cell(props)?;
    let row = u16::try_from(row.checked_sub(state.scroll)?).ok()?;
    let column = u16::try_from(column)
        .ok()?
        .min(editor.width.saturating_sub(1));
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

pub(super) fn rules() -> zui::style::StyleSheet {
    let mut sheet = zui::kit::text_area::rules();
    sheet.extend(&crate::app::notes::preview::rules());
    sheet
}
