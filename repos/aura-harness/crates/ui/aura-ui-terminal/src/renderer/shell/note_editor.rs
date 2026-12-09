//! The note's editor in the main panel: the kit's `TextArea` painted
//! into cells, with what an input method composes set in at the caret
//! (`app/notes/ime.rs`).

use super::super::zui_form::{lay_out_wide, paint_body};
use crate::app::notes::ime::NotesTyping;
use crate::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::component::{Marks, Run};
use zui::kit::{TextArea, TextAreaProps, TextAreaState};
use zui::{Component, Node, ViewCx};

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
        underline(frame.buffer_mut(), editor, &composed.cells(), (look, theme));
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
/// `buffer`, text an input method composes: each row's stretch drawn
/// again as a zui run marked underlined, its colours left as painted.
fn underline(
    buffer: &mut Buffer,
    area: Rect,
    cells: &[(usize, std::ops::Range<usize>)],
    (look, theme): (&zui::Theme, &Theme),
) {
    for (row, columns) in cells {
        let Some(stretch) = stretch(area, *row, columns) else {
            continue;
        };
        let text = shown_text(buffer, stretch);
        let run = Run {
            text,
            marks: Marks {
                underline: true,
                ..Marks::NONE
            },
            ..Run::default()
        };
        // In a column, so the line takes one row, not the whole area.
        let node = Node::column().child(Node::rich(vec![run]));
        let laid = lay_out_wide(&node, look, usize::from(stretch.width));
        paint_body(buffer, stretch, &laid, theme);
    }
}

/// The cells of `columns` of row `row` of `area`, cut to it.
fn stretch(area: Rect, row: usize, columns: &std::ops::Range<usize>) -> Option<Rect> {
    let row = u16::try_from(row).ok().filter(|row| *row < area.height)?;
    let left = u16::try_from(columns.start).ok()?.min(area.width);
    let right = u16::try_from(columns.end)
        .unwrap_or(u16::MAX)
        .min(area.width);
    (right > left).then_some(Rect {
        x: area.x + left,
        y: area.y + row,
        width: right - left,
        height: 1,
    })
}

/// What `stretch`'s cells show: each char once, a wide char's second
/// cell left out.
fn shown_text(buffer: &Buffer, stretch: Rect) -> String {
    let mut text = String::new();
    let mut x = stretch.x;
    while x < stretch.right() {
        let symbol = buffer
            .cell((x, stretch.y))
            .map_or(" ", |cell| cell.symbol());
        text.push_str(symbol);
        let width = unicode_width::UnicodeWidthStr::width(symbol).max(1);
        x = x.saturating_add(u16::try_from(width).unwrap_or(1));
    }
    text
}

pub(super) fn rules() -> zui::style::StyleSheet {
    let mut sheet = zui::kit::text_area::rules();
    sheet.extend(&crate::app::notes::preview::rules());
    sheet
}

