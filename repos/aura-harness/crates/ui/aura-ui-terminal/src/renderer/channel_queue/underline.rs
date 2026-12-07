//! Underlining part of a row already laid out: the columns a link takes,
//! wherever its spans split.

use crate::design;
use crate::renderer::text::display_width;
use ratatui::text::{Line, Span};

/// The columns of `line`'s text from column `from` to its end, trailing
/// blanks left out: what a name padded to its row's width shows of it.
pub(super) fn text_width_at(line: &Line<'_>, from: usize) -> usize {
    let mut column = 0;
    let mut text = String::new();
    for c in line.spans.iter().flat_map(|span| span.content.chars()) {
        if column >= from {
            text.push(c);
        }
        column += display_width(c.encode_utf8(&mut [0; 4]));
    }
    display_width(text.trim_end())
}

/// Underline columns `from..from + width` of `line` as a link under the
/// pointer ([`design::link_style`]), splitting the spans they cross.
pub(super) fn underline_columns(line: &mut Line<'static>, from: usize, width: usize) {
    let to = from + width;
    let mut column = 0;
    let mut spans = Vec::with_capacity(line.spans.len() + 2);
    for span in line.spans.drain(..) {
        let mut parts: Vec<(bool, String)> = Vec::new();
        for c in span.content.chars() {
            let inside = (from..to).contains(&column);
            column += display_width(c.encode_utf8(&mut [0; 4]));
            match parts.last_mut() {
                Some((was, text)) if *was == inside => text.push(c),
                _ => parts.push((inside, c.to_string())),
            }
        }
        if parts.len() <= 1 && !parts.first().is_some_and(|(inside, _)| *inside) {
            spans.push(span);
            continue;
        }
        for (inside, text) in parts {
            let style = if inside {
                design::link_style(span.style, true)
            } else {
                span.style
            };
            spans.push(Span::styled(text, style));
        }
    }
    line.spans = spans;
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::{Modifier, Style};

    fn underlined(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .filter(|span| span.style.add_modifier.contains(Modifier::UNDERLINED))
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn the_columns_of_a_name_are_underlined_across_its_spans() {
        let mut line = Line::from(vec![
            Span::raw(" ●  "),
            Span::styled("fix-par", Style::default()),
            Span::styled("ser      ", Style::default()),
        ]);
        let width = text_width_at(&line, 4);
        assert_eq!(width, "fix-parser".len());
        underline_columns(&mut line, 4, width);
        line.spans.push(Span::raw("RUS1 "));
        assert_eq!(underlined(&line), "fix-parser");
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, " ●  fix-parser      RUS1 ", "the text is as it was");
    }
}
