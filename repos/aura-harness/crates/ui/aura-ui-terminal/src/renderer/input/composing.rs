//! Text an input method is composing, set into the input's text at the
//! cursor while the front end hosts the chat
//! ([`App::set_input_composing`]), so it wraps with the typed text: a
//! long composition takes rows of its own and the box grows and scrolls
//! to hold it. A masked prompt never shows it.

use crate::app::{AppState, Composing};
use crate::App;
use std::ops::Range;

/// The text as drawn with a composition set in.
pub(super) struct Spliced {
    pub(super) display: String,
    /// Chars of `display` before the cursor: the composition's caret
    pub(super) before: usize,
    /// Chars of `display` the composition takes
    pub(super) composing: Option<Range<usize>>,
}

/// `display`, the text as drawn with `before` of its chars before the
/// cursor, with what `app`'s input method composes set in at the cursor.
pub(super) fn splice(app: &App, command: bool, display: String, before: usize) -> Spliced {
    let composing = app.input_composing().filter(|_| !masked(app, command));
    match composing {
        Some(composing) => set_in(&display, before, composing),
        None => Spliced {
            display,
            before,
            composing: None,
        },
    }
}

/// `composing` set into `display` before its char `before`.
fn set_in(display: &str, before: usize, composing: &Composing) -> Spliced {
    let at = display
        .char_indices()
        .nth(before)
        .map_or(display.len(), |(byte, _)| byte);
    let (head, tail) = (
        display.get(..at).unwrap_or(display),
        display.get(at..).unwrap_or_default(),
    );
    let text = &composing.text;
    let chars = text.chars().count();
    let caret = text
        .get(..composing.cursor)
        .map_or(chars, |s| s.chars().count());
    let start = head.chars().count();
    Spliced {
        display: [head, text, tail].concat(),
        before: start + caret,
        composing: Some(start..start + chars),
    }
}

/// Whether the input is shown masked, a dot per character.
fn masked(app: &App, command: bool) -> bool {
    !command
        && match app.state() {
            AppState::LinkCode | AppState::LoginPassword => true,
            AppState::IntegrationInput => app.integration_input_is_secret(),
            _ => false,
        }
}

/// Of the chars `row` of the text as drawn (its first and its end), those
/// `composing` takes, as bytes of the row's `text`.
pub(super) fn row_bytes(
    text: &str,
    row: Range<usize>,
    composing: &Range<usize>,
) -> Option<Range<usize>> {
    let from = composing.start.max(row.start);
    let to = composing.end.min(row.end);
    if from >= to {
        return None;
    }
    let byte = |chars: usize| {
        text.char_indices()
            .nth(chars - row.start)
            .map_or(text.len(), |(byte, _)| byte)
    };
    Some(byte(from)..byte(to))
}

/// The char of what is typed a row starting at char `start` of the text
/// as drawn starts at: composed chars before it don't count.
pub(super) fn typed_start(start: usize, composing: &Range<usize>) -> usize {
    if start >= composing.end {
        start - composing.len()
    } else {
        start.min(composing.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composing(text: &str, cursor: usize) -> Composing {
        Composing {
            text: text.to_string(),
            cursor,
        }
    }

    #[test]
    fn a_composition_goes_in_at_the_cursor_and_takes_its_caret() {
        let got = set_in("ab", 1, &composing("\u{306b}\u{307b}", 3));
        assert_eq!(got.display, "a\u{306b}\u{307b}b");
        assert_eq!(got.before, 2, "after the first composed char");
        assert_eq!(got.composing, Some(1..3));
        let end = set_in("ab", 9, &composing("x", 1));
        assert_eq!(end.display, "abx");
        assert_eq!(end.before, 3);
    }

    #[test]
    fn a_row_says_which_of_its_bytes_are_composed() {
        let range = 2..5;
        // The row holds chars 3..6: "\u{3042}\u{3044}z".
        let text = "\u{3042}\u{3044}z";
        assert_eq!(row_bytes(text, 3..6, &range), Some(0..6));
        assert_eq!(row_bytes("ab", 0..2, &range), None);
        assert_eq!(row_bytes("abc", 0..3, &range), Some(2..3));
    }

    #[test]
    fn row_starts_count_only_typed_chars() {
        let range = 4..10;
        assert_eq!(typed_start(2, &range), 2);
        assert_eq!(typed_start(4, &range), 4);
        assert_eq!(typed_start(7, &range), 4);
        assert_eq!(typed_start(12, &range), 6);
    }
}
