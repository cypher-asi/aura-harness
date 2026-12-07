//! Delimiter runs, escapes, code spans, and emphasis.

use ratatui::style::Modifier;

pub(super) fn run_length(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .take_while(|&&b| b == bytes[start])
        .count()
}

fn char_before(text: &str, i: usize) -> Option<char> {
    text[..i].chars().next_back()
}

fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..).and_then(|rest| rest.chars().next())
}

/// `\*` and friends: the escaped ASCII punctuation character.
pub(super) fn escaped_char(text: &str, i: usize) -> Option<&str> {
    let next = *text.as_bytes().get(i + 1)?;
    next.is_ascii_punctuation().then(|| &text[i + 1..i + 2])
}

/// A code span opened by the backtick run at `i`: its content and the
/// index just past the closing run.
pub(super) fn code_span(text: &str, i: usize) -> Option<(&str, usize)> {
    let bytes = text.as_bytes();
    let ticks = run_length(bytes, i);
    let content_start = i + ticks;
    let mut j = content_start;
    while j < bytes.len() {
        if bytes[j] == b'`' {
            let run = run_length(bytes, j);
            if run == ticks {
                let code = &text[content_start..j];
                let code = match code.strip_prefix(' ').and_then(|c| c.strip_suffix(' ')) {
                    Some(inner) if !inner.trim().is_empty() => inner,
                    _ => code,
                };
                return Some((code, j + run));
            }
            j += run;
        } else {
            j += 1;
        }
    }
    None
}

/// Emphasis opened by the delimiter run at `i`: the inner text, the
/// modifier it applies, and the index just past the closing run.
pub(super) fn emphasis(text: &str, i: usize) -> Option<(&str, Modifier, usize)> {
    let bytes = text.as_bytes();
    let delimiter = bytes[i];
    let run = run_length(bytes, i);
    let modifier = match (delimiter, run) {
        (b'~', 2) => Modifier::CROSSED_OUT,
        (b'*' | b'_', 1) => Modifier::ITALIC,
        (b'*' | b'_', 2) => Modifier::empty(),
        (b'*' | b'_', 3) => Modifier::ITALIC,
        _ => return None,
    };
    let intraword_ok = delimiter != b'_';
    if char_at(text, i + run).is_none_or(char::is_whitespace) {
        return None;
    }
    if !intraword_ok && char_before(text, i).is_some_and(char::is_alphanumeric) {
        return None;
    }

    let content_start = i + run;
    let mut j = content_start;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' if escaped_char(text, j).is_some() => j += 2,
            b'`' => match code_span(text, j) {
                Some((_, end)) => j = end,
                None => j += run_length(bytes, j),
            },
            b if b == delimiter => {
                let closing = run_length(bytes, j);
                let closes = closing == run
                    && j > content_start
                    && !char_before(text, j).is_some_and(char::is_whitespace)
                    && (intraword_ok || !char_at(text, j + run).is_some_and(char::is_alphanumeric));
                if closes {
                    return Some((&text[content_start..j], modifier, j + run));
                }
                j += closing;
            }
            _ => j += 1,
        }
    }
    None
}
