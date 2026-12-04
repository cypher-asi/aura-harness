//! Selected text in a line being typed into: the selected part drawn in
//! the theme's selection colors (`selection` behind, `on_selection` on
//! it), as a selected list row is, the rest in its own style. The input
//! box, a dialog's field and a heading being renamed all draw it so.

use crate::themes::Theme;
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// `style` as the selected part of a text takes it: the selection's
/// colors over whatever else it has, such as a chip's underline.
#[must_use]
pub fn selected_style(style: Style, theme: &Theme) -> Style {
    style
        .fg(theme.colors.on_selection)
        .bg(theme.colors.selection)
}

/// `part`, the bytes of a text from `offset` on, in `style`, with what of
/// it `selection` (bytes of the whole text) takes in the selection's
/// colors. Empty pieces are left out.
#[must_use]
pub fn selected_spans(
    part: &str,
    offset: usize,
    selection: Option<&Range<usize>>,
    style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let local = selection.map(|selection| {
        let clip = |at: usize| at.saturating_sub(offset).min(part.len());
        clip(selection.start)..clip(selection.end)
    });
    let pieces = local.and_then(|local| {
        Some((
            part.get(..local.start)?,
            part.get(local.clone())?,
            part.get(local.end..)?,
        ))
    });
    let Some((before, chosen, after)) = pieces else {
        return vec![Span::styled(part.to_owned(), style)];
    };
    [
        (before, style),
        (chosen, selected_style(style, theme)),
        (after, style),
    ]
    .into_iter()
    .filter(|(text, _)| !text.is_empty())
    .map(|(text, style)| Span::styled(text.to_owned(), style))
    .collect()
}

/// A line being typed into with part of it selected, `width` columns:
/// `lead`, then `text` in `style` with `selected` (bytes of it) in the
/// selection's colors. Text is dropped from the left while the line is
/// too wide, so its end stays in view, as the caret's does in
/// [`super::caret_line`].
#[must_use]
pub fn selection_line<'a>(
    lead: Vec<Span<'a>>,
    text: &str,
    selected: &Range<usize>,
    width: usize,
    style: Style,
    theme: &Theme,
) -> Line<'a> {
    let lead_width: usize = lead.iter().map(Span::width).sum();
    let room = width.saturating_sub(lead_width);
    let mut start = 0;
    while text.get(start..).is_some_and(|shown| shown.width() > room) {
        start += text[start..].chars().next().map_or(1, char::len_utf8);
    }
    let shown = text.get(start..).unwrap_or_default();
    let mut line = lead;
    line.extend(selected_spans(shown, start, Some(selected), style, theme));
    Line::from(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    fn pieces(spans: &[Span<'_>], theme: &Theme) -> Vec<(String, bool)> {
        spans
            .iter()
            .map(|span| {
                let lit = span.style.bg == Some(theme.colors.selection)
                    && span.style.fg == Some(theme.colors.on_selection);
                (span.content.to_string(), lit)
            })
            .collect()
    }

    #[test]
    fn the_selected_bytes_take_the_selection_colors() {
        let theme = Theme::cyber();
        let plain = Style::default().fg(Color::Red);
        let spans = selected_spans("hello world", 0, Some(&(6..11)), plain, &theme);
        assert_eq!(
            pieces(&spans, &theme),
            [("hello ".to_string(), false), ("world".to_string(), true)]
        );
        let spans = selected_spans("world", 6, Some(&(0..8)), plain, &theme);
        assert_eq!(
            pieces(&spans, &theme),
            [("wo".to_string(), true), ("rld".to_string(), false)],
            "a part starting at byte 6 of the text"
        );
        let spans = selected_spans("é", 0, Some(&(0..1)), plain, &theme);
        assert_eq!(pieces(&spans, &theme), [("é".to_string(), false)]);
    }

    #[test]
    fn a_selection_line_keeps_its_end_in_view() {
        let theme = Theme::cyber();
        let lead = vec![Span::raw("  ")];
        let text = "abcdefghij";
        let line = selection_line(lead, text, &(0..10), 8, Style::default(), &theme);
        assert_eq!(line.width(), 8);
        let shown: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(shown, "  efghij");
        assert_eq!(
            pieces(&line.spans[1..], &theme),
            [("efghij".to_string(), true)]
        );
    }
}
