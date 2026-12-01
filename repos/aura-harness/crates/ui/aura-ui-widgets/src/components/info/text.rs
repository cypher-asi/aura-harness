//! Cutting and wrapping an info body's text to its columns.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// `text` on one line, cut to `width` columns and ending in `…` when cut.
/// Line breaks and other control characters turn into spaces, but unlike
/// [`super::super::truncate_record_info`] runs of spaces are kept, so text
/// spaced into columns stays in them.
pub fn truncate_line(text: &str, width: usize) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = line.trim_end();
    if line.width() <= width {
        return line.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut cut = String::new();
    let mut used = 1;
    for c in line.chars() {
        let char_width = c.width().unwrap_or(0);
        if used + char_width > width {
            break;
        }
        used += char_width;
        cut.push(c);
    }
    cut.push('…');
    cut
}

/// `text` broken at spaces into lines at most `width` columns wide; a
/// word longer than a line is broken where it reaches the edge.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for word in text.split_whitespace() {
        if used > 0 && used + 1 + word.width() > width {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        if used > 0 {
            line.push(' ');
            used += 1;
        }
        for c in word.chars() {
            let char_width = c.width().unwrap_or(0);
            if used > 0 && used + char_width > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(c);
            used += char_width;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}
