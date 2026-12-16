//! The note's editor in the main panel: the kit's `TextArea` painted
//! into cells, with what an input method composes set in at the caret
//! (`app/notes/ime.rs`), the sidekick's streaming edit ghosted over the
//! text (`app/notes/ghost.rs`) and the selection toolbar over the
//! selection (`app/notes/toolbar.rs`).

use super::super::zui_form::{lay_out_wide, paint_body};
use crate::app::notes::ime::NotesTyping;
use crate::app::notes::shown::Marking;
use crate::app::notes::toolbar::{
    self, button_spans, button_text, toolbar_place, ToolbarAction, BUTTONS,
};
use crate::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::component::{Marks, Run};
use zui::kit::{TextArea, TextAreaProps, TextAreaState};
use zui::{Component, Node, ViewCx};

/// Draw the note open in `editor`, with `look`: the text, what is shown
/// over it (a composition, the sidekick's streaming edit) and the
/// selection toolbar; note its caret and the toolbar's buttons.
pub(super) fn render(
    frame: &mut Frame,
    editor: Rect,
    app: &mut App,
    (look, theme): (&zui::Theme, &Theme),
) {
    app.shell.notes.toolbar.clear();
    let Some(open) = app.shell.notes.note.as_ref() else {
        return;
    };
    let props = open.props(editor);
    let mode = app.shell.notes.settings.editor.markdown_mode;
    let typing = app.notes_typing() == Some(NotesTyping::Editor);
    let composing = typing.then(|| app.notes_composing()).flatten();
    let mut shown = match composing {
        Some(composing) => Some(open.composed(composing, mode, &props)),
        None => (app.sidekick_ghost()).map(|edits| open.ghosted(&edits, mode, &props)),
    };
    let (state, props) = match &shown {
        Some(shown) => (&shown.editor, &shown.props),
        None => (&open.editor, &props),
    };
    let node = TextArea::view(props, state, &ViewCx::new(Instant::now(), look));
    let caret = caret_cell(state, props, editor);
    let toolbar = (app.toolbar_shown())
        .then(|| toolbar_place(state, props, editor))
        .flatten();
    let buffer = frame.buffer_mut();
    paint_body(
        buffer,
        editor,
        &lay_out_wide(&node, look, usize::from(editor.width)),
        theme,
    );
    if let Some(shown) = shown.as_mut() {
        for (range, marking) in shown.marked.clone() {
            let cells = shown.cells(&range);
            mark_cells(buffer, editor, (&cells, marks(marking)), (look, theme));
        }
    }
    if let Some(place) = toolbar {
        app.shell.notes.toolbar = draw_toolbar(buffer, place, (look, theme));
    }
    if typing {
        app.shell.notes.caret = caret;
    }
}

/// The marks a [`Marking`] draws.
fn marks(marking: Marking) -> Marks {
    match marking {
        Marking::Underline => Marks {
            underline: true,
            ..Marks::NONE
        },
        Marking::Strike => Marks {
            crossed_out: true,
            ..Marks::NONE
        },
    }
}

/// The toolbar's buttons drawn in `place`; where each went.
fn draw_toolbar(
    buffer: &mut Buffer,
    place: Rect,
    (look, theme): (&zui::Theme, &Theme),
) -> Vec<(Rect, ToolbarAction)> {
    let buttons = BUTTONS
        .iter()
        .map(|(label, _)| Node::text(button_text(label)).class(toolbar::BUTTON));
    // In a column, so the bar takes one row, not the whole area.
    let node = Node::column().child(Node::row().class(toolbar::BAR).children(buttons));
    paint_body(
        buffer,
        place,
        &lay_out_wide(&node, look, usize::from(place.width)),
        theme,
    );
    let (spans, _) = button_spans();
    spans
        .into_iter()
        .filter(|(x, _, _)| *x < place.width)
        .map(|(x, width, action)| {
            let cells = Rect {
                x: place.x + x,
                width: width.min(place.width - x),
                ..place
            };
            (cells, action)
        })
        .collect()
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

/// Mark `cells` (rows and columns from `area`'s top-left) of `buffer`
/// with `marks`, which the kit's styles can't set: each row's stretch
/// drawn again as a zui run with them, its colours left as painted.
fn mark_cells(
    buffer: &mut Buffer,
    area: Rect,
    (cells, marks): (&[(usize, std::ops::Range<usize>)], Marks),
    (look, theme): (&zui::Theme, &Theme),
) {
    for (row, columns) in cells {
        let Some(stretch) = stretch(area, *row, columns) else {
            continue;
        };
        let run = Run {
            text: shown_text(buffer, stretch),
            marks,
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
