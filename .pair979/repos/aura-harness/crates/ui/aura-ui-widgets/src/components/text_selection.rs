//! Selected text: the selected part drawn in the theme's text-selection
//! colors ([`ThemeColors::text_selection`]: the accent behind,
//! `on_text_selection` on it), the rest in its own style. The input box,
//! a dialog's field, a heading being renamed and a search field draw it
//! through [`selected_style`]; a drag over the grid's cells marks them
//! with [`selected_cell_style`].
//!
//! [`ThemeColors::text_selection`]: crate::themes::ThemeColors::text_selection

use crate::themes::Theme;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// `style` as the selected part of a text takes it: the text-selection
/// colors over whatever else it has, such as a chip's underline.
#[must_use]
pub fn selected_style(style: Style, theme: &Theme) -> Style {
    let (fill, ink) = theme.colors.text_selection();
    style.fg(ink).bg(fill)
}

/// The patch that marks a drawn cell as selected text, laid over it with
/// `Buffer::set_style`. The colors are stored the other way round (`fg`
/// the fill, `bg` the ink) under `REVERSED`, so that a terminal and a
/// front end that applies reverse video both show the accent behind
/// black text; `REVERSED` stays the mark a front end tells selected cells
/// by. `DIM` is dropped so the ink stays solid.
#[must_use]
pub fn selected_cell_style(theme: &Theme) -> Style {
    let (fill, ink) = theme.colors.text_selection();
    Style::default()
        .fg(fill)
        .bg(ink)
        .add_modifier(Modifier::REVERSED)
        .remove_modifier(Modifier::DIM)
}

/// `part`, the bytes of a text from `offset` on, in `style`, with what of
/// it `selection` (bytes of the whole text) takes in the text-selection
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
/// text-selection colors. Text is dropped from the left while the line is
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
    use ratatui::buffer::Cell;
    use ratatui::style::Color;

    fn pieces(spans: &[Span<'_>], theme: &Theme) -> Vec<(String, bool)> {
        let (fill, ink) = theme.colors.text_selection();
        spans
            .iter()
            .map(|span| {
                let lit = span.style.bg == Some(fill) && span.style.fg == Some(ink);
                (span.content.to_string(), lit)
            })
            .collect()
    }

    #[test]
    fn selected_text_is_the_accent_behind_black_ink() {
        for theme in [Theme::cyber(), Theme::day()] {
            let style = selected_style(Style::default().fg(Color::Red), &theme);
            assert_eq!(style.bg, Some(theme.colors.success), "{}", theme.name);
            assert_eq!(style.fg, Some(crate::themes::JET), "{}", theme.name);
        }
    }

    #[test]
    fn a_selected_cell_reverses_into_the_accent_behind_black_ink() {
        let theme = Theme::cyber();
        let mut cell = Cell::new("x");
        cell.set_fg(Color::Red).set_bg(Color::Blue);
        cell.modifier.insert(Modifier::DIM | Modifier::BOLD);
        cell.set_style(selected_cell_style(&theme));
        let (fill, ink) = theme.colors.text_selection();
        // Stored swapped, so reverse video shows the fill behind the ink.
        assert_eq!((cell.fg, cell.bg), (fill, ink));
        assert!(cell.modifier.contains(Modifier::REVERSED));
        assert!(
            !cell.modifier.contains(Modifier::DIM),
            "the ink stays solid"
        );
        assert!(cell.modifier.contains(Modifier::BOLD), "the rest is kept");
        assert_eq!(cell.symbol(), "x");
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
