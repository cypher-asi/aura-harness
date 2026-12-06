//! The input handed to a front end that draws its text itself
//! ([`HostedInput`]): the rows the plan wrapped, the caret and the
//! placeholder, in place of the cells they would take, and which of each
//! row's bytes an input method is composing.

use super::{composing, Plan, TextArea};
use crate::view::chat::{HostedInput, InputFace, InputRow, Span, SpanStyle};
use crate::App;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use unicode_width::UnicodeWidthChar;

/// The input of `plan`, its text in `text`, as handed over, its cells
/// left blank and marked for [`crate::app::App::input_clip`]; the caret
/// shows unless a modal hides it or keys go to a list's search, whose
/// caret is the cursor then.
pub(super) fn hosted(
    buffer: &mut Buffer,
    plan: &Plan<'_>,
    text: &TextArea,
    app: &App,
) -> HostedInput {
    let caret = app.modal().is_none() && !app.typing_in_search();
    let shown = plan.shown;
    let rows: Vec<InputRow> = (plan.rows.iter().take(shown.visible).enumerate())
        .map(|(i, spans)| {
            let first = plan.starts.get(shown.top + i).copied();
            let end = plan.starts.get(shown.top + i + 1).copied();
            let mut row = row(spans, first);
            if let (Some(selected), Some(first)) = (&plan.selected, first) {
                let chars = first..end.unwrap_or(usize::MAX);
                row.selected = composing::row_bytes(&row.text(), chars, selected);
            }
            if let (Some(composing), Some(first)) = (&plan.composing, first) {
                let chars = first..end.unwrap_or(usize::MAX);
                row.composing = composing::row_bytes(&row.text(), chars, composing);
                row.start = composing::typed_start(first, composing);
            }
            row
        })
        .collect();
    let (row, col) = plan.cursor;
    let caret = (caret && (shown.top..shown.top + shown.visible).contains(&row)).then(|| {
        let index = row - shown.top;
        let byte = rows
            .get(index)
            .map_or(0, |line| byte_at_column(&line.text(), col));
        (index, byte)
    });
    let area = Rect {
        x: text.x,
        y: text.y,
        width: text.width,
        height: u16::try_from(shown.visible).unwrap_or(u16::MAX),
    }
    .intersection(buffer.area);
    aura_ui_widgets::zui_look::cell_lines::host(buffer, area);
    // Anything typed while the terminal shows is typed into it.
    let face = if app.terminal_pane() {
        InputFace::Terminal
    } else {
        InputFace::Prose
    };
    HostedInput {
        text: area,
        rows,
        caret,
        placeholder: plan.placeholder.clone(),
        face,
    }
}

/// A row of styled spans as handed over: underlined spans are chips.
fn row(spans: &[ratatui::text::Span<'static>], start: Option<usize>) -> InputRow {
    let mut chips = Vec::new();
    let mut at = 0;
    let spans = spans
        .iter()
        .map(|span| {
            let text = span.content.to_string();
            if span.style.add_modifier.contains(Modifier::UNDERLINED) {
                chips.push(at..at + text.len());
            }
            at += text.len();
            Span {
                text,
                style: SpanStyle {
                    fg: span.style.fg,
                    bold: span.style.add_modifier.contains(Modifier::BOLD),
                    italic: span.style.add_modifier.contains(Modifier::ITALIC),
                    ..SpanStyle::default()
                },
                link: None,
            }
        })
        .collect();
    InputRow {
        spans,
        chips,
        composing: None,
        start: start.unwrap_or(0),
        selected: None,
    }
}

/// The byte of `text` that starts `columns` cells in.
fn byte_at_column(text: &str, columns: usize) -> usize {
    let mut used = 0;
    for (byte, c) in text.char_indices() {
        if used >= columns {
            return byte;
        }
        used += c.width().unwrap_or(0);
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::byte_at_column;

    #[test]
    fn a_column_is_the_byte_after_the_characters_before_it() {
        assert_eq!(byte_at_column("abc", 0), 0);
        assert_eq!(byte_at_column("abc", 2), 2);
        assert_eq!(byte_at_column("abc", 9), 3);
        assert_eq!(byte_at_column("\u{e9}t\u{e9}", 1), 2);
        assert_eq!(byte_at_column("\u{4e2d}a", 2), 3);
    }
}
