//! One line of text being typed into, shown in a fixed number of
//! columns, in the terminal's cells: which of its bytes show
//! ([`window`]), the spans that draw them with the selection in the
//! text-selection colours, and which byte a column of it stands for
//! ([`point_at`]). Every single-line field draws through it (a list's
//! search row, a heading renamed in place, a dialog's text field), so
//! they scroll, select and take the pointer alike.
//!
//! The scrolling and the pointer are zui's text input's
//! (`zui::kit::text_input::line`), measured here with the terminal's
//! character widths; the spans are this crate's, in the aura theme.

use super::text_selection::selected_spans;
use crate::themes::Theme;
use ratatui::style::Style;
use ratatui::text::Span;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;
use zui::kit::text_input::line;

pub use line::{floor_boundary, LinePoint};

/// The columns `c` takes in a terminal.
fn cells(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// The bytes of `text` shown in `room` columns with the caret at byte
/// `caret`, starting at `pinned` unless the caret is out of view that
/// way or there is room to show more of the text on the left
/// ([`line::window`]).
#[must_use]
pub fn window(text: &str, caret: usize, room: usize, pinned: usize) -> Range<usize> {
    line::window(text, caret, room, pinned, cells)
}

/// What column `column` of a text area `room` wide, showing `text` from
/// byte `start`, stands for ([`line::point_at`]).
#[must_use]
pub fn point_at(text: &str, start: usize, room: usize, column: usize) -> LinePoint {
    line::point_at(text, start, room, column, cells)
}

/// The shown bytes `window` of `text` in `style`, with what `selection`
/// (bytes of the whole text) takes in the text-selection colours.
#[must_use]
pub fn shown_spans(
    text: &str,
    window: &Range<usize>,
    selection: Option<&Range<usize>>,
    style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let part = text.get(window.clone()).unwrap_or_default();
    selected_spans(part, window.start, selection, style, theme)
}

/// [`shown_spans`] with the caret's cell lit: the character at byte
/// `caret`, or a blank after the text, in the foreground's colours
/// reversed.
#[must_use]
pub fn caret_spans(
    text: &str,
    window: &Range<usize>,
    (caret, selection): (usize, Option<&Range<usize>>),
    style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let caret = floor_boundary(text, caret).clamp(window.start, window.end);
    let under_end = text[caret..]
        .chars()
        .next()
        .map_or(caret, |c| caret + c.len_utf8())
        .min(window.end.max(caret));
    let caret_style = Style::default()
        .fg(theme.colors.background)
        .bg(theme.colors.foreground);
    let under = match text.get(caret..under_end) {
        Some(under) if !under.is_empty() => under.to_owned(),
        _ => " ".to_owned(),
    };
    let mut spans = shown_spans(text, &(window.start..caret), selection, style, theme);
    spans.push(Span::styled(under, caret_style));
    spans.extend(shown_spans(
        text,
        &(under_end..window.end),
        selection,
        style,
        theme,
    ));
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_keeps_its_start_and_scrolls_only_to_the_caret() {
        let text = "abcdefghij";
        // (caret, room, pinned, shown)
        let cases = [
            (10, 5, 0, 6..10),
            (3, 5, 6, 3..8),
            (8, 5, 6, 6..10),
            (7, 5, 6, 6..10),
            (2, 20, 4, 0..10),
            (0, 4, 0, 0..4),
            (10, 4, 2, 7..10),
        ];
        for (caret, room, pinned, shown) in cases {
            assert_eq!(
                window(text, caret, room, pinned),
                shown,
                "{caret} {room} {pinned}"
            );
        }
    }

    #[test]
    fn moving_the_caret_inside_the_window_moves_nothing() {
        let text = "one two three four";
        let at_end = window(text, text.len(), 8, 0);
        for caret in at_end.clone() {
            let caret = floor_boundary(text, caret);
            assert_eq!(
                window(text, caret, 8, at_end.start),
                at_end,
                "caret {caret}"
            );
        }
    }

    #[test]
    fn columns_map_to_bytes_with_wide_characters() {
        let text = "a日b";
        // (column, point)
        let cases = [
            (0, LinePoint::At(0)),
            (1, LinePoint::At(1)),
            (2, LinePoint::At(4)),
            (3, LinePoint::At(4)),
            (4, LinePoint::At(5)),
            (5, LinePoint::At(5)),
            (8, LinePoint::After),
        ];
        for (column, point) in cases {
            assert_eq!(point_at(text, 0, 8, column), point, "{column}");
        }
        assert_eq!(
            point_at("abcdef", 3, 4, 1),
            LinePoint::At(4),
            "from the start shown"
        );
    }

    #[test]
    fn the_caret_cell_is_lit_and_takes_no_column() {
        let theme = Theme::cyber();
        let spans = caret_spans("abc", &(0..3), (1, None), Style::default(), &theme);
        let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
        assert_eq!(text, "abc");
        assert_eq!(spans[1].style.bg, Some(theme.colors.foreground));
        let spans = caret_spans("abc", &(0..3), (3, None), Style::default(), &theme);
        let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
        assert_eq!(text, "abc ", "a blank past the end");
    }
}
