//! One line of text being typed into, shown in a fixed number of
//! columns: which of its bytes show ([`window`]), the spans that draw
//! them with the selection in the text-selection colours, and which byte
//! a column of it stands for ([`point_at`]). Every single-line field
//! draws through it (a list's search row, a heading renamed in place, a
//! dialog's text field), so they scroll, select and take the pointer
//! alike.
//!
//! The window keeps the first byte it showed last (`pinned`) and moves
//! only as far as brings the caret back into view, so the text never
//! moves under a click or a drag inside it. One column at the end is
//! always kept for the caret past the last character, whether the caret
//! is there or not, so moving the caret alone never shifts the text.

use super::text_selection::selected_spans;
use crate::themes::Theme;
use ratatui::style::Style;
use ratatui::text::Span;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

/// Where a column of a field's text area is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePoint {
    /// Left of the text area
    Before,
    /// Before this byte of the text
    At(usize),
    /// Right of the text area
    After,
}

/// `at`, at most `text`'s end, or the char boundary before it.
#[must_use]
pub fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn width(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// The bytes of `text` shown in `room` columns with the caret at byte
/// `caret`, starting at `pinned` unless the caret is out of view that
/// way or there is room to show more of the text on the left.
#[must_use]
pub fn window(text: &str, caret: usize, room: usize, pinned: usize) -> Range<usize> {
    let room = room.max(1);
    let caret = floor_boundary(text, caret);
    let mut start = floor_boundary(text, pinned.min(caret));
    let caret_cell = text[caret..]
        .chars()
        .next()
        .map_or(1, |c| c.width().unwrap_or(1).max(1));
    while start < caret && width(&text[start..caret]) + caret_cell > room {
        start += text[start..].chars().next().map_or(1, char::len_utf8);
    }
    // Text deleted from the end leaves room: show more of the start. The
    // column kept for a caret at the end counts whether it is there or
    // not, so this never moves with the caret alone.
    let mut tail = width(&text[start..]) + 1;
    while let Some(c) = text[..start].chars().next_back() {
        let more = c.width().unwrap_or(0);
        if tail + more > room {
            break;
        }
        tail += more;
        start -= c.len_utf8();
    }
    let mut end = start;
    let mut used = 0;
    for c in text[start..].chars() {
        let w = c.width().unwrap_or(0);
        if used + w > room {
            break;
        }
        used += w;
        end += c.len_utf8();
    }
    start..end
}

/// What column `column` of a text area `room` wide, showing `text` from
/// byte `start`, stands for: a cell on a character is before it, the
/// second cell of a wide one after it, and a cell past the text its end.
#[must_use]
pub fn point_at(text: &str, start: usize, room: usize, column: usize) -> LinePoint {
    if column >= room.max(1) {
        return LinePoint::After;
    }
    let start = floor_boundary(text, start);
    let mut used = 0;
    for (i, c) in text[start..].char_indices() {
        let w = c.width().unwrap_or(0);
        if column < used + w {
            let after = if column > used { c.len_utf8() } else { 0 };
            return LinePoint::At(start + i + after);
        }
        used += w;
    }
    LinePoint::At(text.len())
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
