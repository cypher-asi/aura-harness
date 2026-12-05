//! One line of text being typed into, shown in a fixed number of
//! columns: which of its bytes show ([`window`]) and which byte a column
//! of it stands for ([`point_at`]). A backend that draws a single-line
//! field in columns (a terminal's cells) scrolls, selects and takes the
//! pointer through these, so every field does alike.
//!
//! The window keeps the first byte it showed last (`pinned`) and moves
//! only as far as brings the caret back into view, so the text never
//! moves under a click or a drag inside it. One column at the end is
//! always kept for the caret past the last character, whether the caret
//! is there or not, so moving the caret alone never shifts the text.
//!
//! How many columns a character takes is the backend's to say
//! ([`CharWidth`]): zui uses only the standard library, and a terminal
//! measures with its own tables (East Asian wide characters take two).

use std::ops::Range;

/// The columns a character takes: 0 for one that takes none, such as a
/// combining mark.
pub type CharWidth = fn(char) -> usize;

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

fn width(text: &str, of: CharWidth) -> usize {
    text.chars().map(of).sum()
}

/// The bytes of `text` shown in `room` columns with the caret at byte
/// `caret`, starting at `pinned` unless the caret is out of view that
/// way or there is room to show more of the text on the left.
#[must_use]
pub fn window(text: &str, caret: usize, room: usize, pinned: usize, of: CharWidth) -> Range<usize> {
    let room = room.max(1);
    let caret = floor_boundary(text, caret);
    let mut start = floor_boundary(text, pinned.min(caret));
    let caret_cell = text[caret..].chars().next().map_or(1, |c| of(c).max(1));
    while start < caret && width(&text[start..caret], of) + caret_cell > room {
        start += text[start..].chars().next().map_or(1, char::len_utf8);
    }
    // Text deleted from the end leaves room: show more of the start. The
    // column kept for a caret at the end counts whether it is there or
    // not, so this never moves with the caret alone.
    let mut tail = width(&text[start..], of) + 1;
    while let Some(c) = text[..start].chars().next_back() {
        let more = of(c);
        if tail + more > room {
            break;
        }
        tail += more;
        start -= c.len_utf8();
    }
    let mut end = start;
    let mut used = 0;
    for c in text[start..].chars() {
        let w = of(c);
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
pub fn point_at(text: &str, start: usize, room: usize, column: usize, of: CharWidth) -> LinePoint {
    if column >= room.max(1) {
        return LinePoint::After;
    }
    let start = floor_boundary(text, start);
    let mut used = 0;
    for (i, c) in text[start..].char_indices() {
        let w = of(c);
        if column < used + w {
            let after = if column > used { c.len_utf8() } else { 0 };
            return LinePoint::At(start + i + after);
        }
        used += w;
    }
    LinePoint::At(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal's widths for the text here: ASCII one column, the
    /// CJK ideographs two.
    fn cells(c: char) -> usize {
        if c.is_ascii() {
            1
        } else {
            2
        }
    }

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
                window(text, caret, room, pinned, cells),
                shown,
                "{caret} {room} {pinned}"
            );
        }
    }

    #[test]
    fn moving_the_caret_inside_the_window_moves_nothing() {
        let text = "one two three four";
        let at_end = window(text, text.len(), 8, 0, cells);
        for caret in at_end.clone() {
            let caret = floor_boundary(text, caret);
            assert_eq!(
                window(text, caret, 8, at_end.start, cells),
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
            assert_eq!(point_at(text, 0, 8, column, cells), point, "{column}");
        }
        assert_eq!(
            point_at("abcdef", 3, 4, 1, cells),
            LinePoint::At(4),
            "from the start shown"
        );
    }

    #[test]
    fn a_boundary_inside_a_character_falls_back_to_its_start() {
        assert_eq!(floor_boundary("a日b", 2), 1);
        assert_eq!(floor_boundary("ab", 9), 2);
    }
}
