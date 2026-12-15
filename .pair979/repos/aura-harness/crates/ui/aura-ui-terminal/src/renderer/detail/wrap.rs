//! Text as the terminal draws it: control characters made visible, and
//! lines wrapped to the view.
//!
//! Code keeps [`hard_wrap`], character by character under its gutter.
//! Prose and a run's output use [`hang_wrap`]: rows break after
//! whitespace, a path separator (`/`, `\`) or `::`, by character only
//! when one word is wider than the row, and each row after the first is
//! indented under the start of the line's text (a hanging indent), so a
//! wrapped line reads as one. [`row_count`] counts the same rows without
//! building them, so measuring and drawing always agree.

use super::super::text::display_width;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

pub(super) const TAB: &str = "    ";

/// Tabs as spaces and other control characters as `�`, so the terminal
/// draws exactly what is measured.
pub(super) fn sanitize(line: &str) -> String {
    if !line.chars().any(char::is_control) {
        return line.to_string();
    }
    line.chars()
        .map(|c| match c {
            '\t' => TAB.to_string(),
            c if c.is_control() => '\u{fffd}'.to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// Break `line` into rows at most `width` columns wide, character by
/// character, starting each continuation row with `indent`.
pub(super) fn hard_wrap<'a>(line: Line<'a>, width: usize, indent: &str) -> Vec<Line<'a>> {
    if line.width() <= width {
        return vec![line];
    }
    let indent_width = display_width(indent);
    let mut rows: Vec<Line<'a>> = Vec::new();
    let mut current: Vec<Span<'a>> = Vec::new();
    let mut used = 0;
    for span in line.spans {
        let mut piece = String::new();
        for c in span.content.chars() {
            let w = c.width().unwrap_or(0);
            if used + w > width && used > indent_width {
                if !piece.is_empty() {
                    current.push(Span::styled(std::mem::take(&mut piece), span.style));
                }
                rows.push(Line::from(std::mem::take(&mut current)));
                current.push(Span::raw(indent.to_string()));
                used = indent_width;
            }
            piece.push(c);
            used += w;
        }
        if !piece.is_empty() {
            current.push(Span::styled(piece, span.style));
        }
    }
    rows.push(Line::from(current));
    rows
}

/// Display width of the whitespace `text` starts with.
pub(super) fn leading_width(text: &str) -> usize {
    text.chars()
        .take_while(|c| c.is_whitespace())
        .map(|c| c.width().unwrap_or(0))
        .sum()
}

/// How far the rows after the first of `text` are indented in a view
/// `width` wide: under its text, past its leading whitespace, but at
/// most half the width, so every row still has room to make progress.
pub(super) fn hanging_indent(text: &str, width: usize) -> usize {
    leading_width(text).min(width / 2)
}

/// Call `on_start` with the byte offset of each row of `text` after the
/// first, for a first row `first` columns wide and the rest `rest` wide.
/// Whitespace at a break is left at the end of the row before it, so a
/// row after the first starts at its first word.
fn each_row_start(text: &str, first: usize, rest: usize, mut on_start: impl FnMut(usize)) {
    let mut room = first.max(1);
    let (mut pos, mut row_start, mut used) = (0, 0, 0);
    // Where the row may break last: right after a break point in it
    let mut point: Option<usize> = None;
    let mut at_row_start = false;
    let mut seen_word = false;
    while let Some(c) = text[pos..].chars().next() {
        let next = pos + c.len_utf8();
        if at_row_start {
            if c.is_whitespace() {
                pos = next;
                continue;
            }
            at_row_start = false;
            row_start = pos;
            on_start(pos);
        }
        let width = c.width().unwrap_or(0);
        if used + width > room && used > 0 {
            // The part after the break point is laid out again on the
            // new row, so it breaks there too when it is still too wide.
            // Whitespace that doesn't fit is where the row breaks; a word
            // too wide for a row of its own breaks where it overflows.
            if !c.is_whitespace() {
                let carried = point
                    .filter(|point| *point > row_start)
                    .filter(|point| word_width(&text[*point..]) <= rest.max(1));
                pos = carried.unwrap_or(pos);
            }
            (used, room, point) = (0, rest.max(1), None);
            (at_row_start, seen_word) = (true, false);
            continue;
        }
        let double_colon = c == ':' && text[..pos].ends_with(':');
        let breaks = if c.is_whitespace() {
            seen_word
        } else {
            seen_word = true;
            matches!(c, '/' | '\\') || double_colon
        };
        if breaks {
            point = Some(next);
        }
        used += width;
        pos = next;
    }
}

/// Display width of the word `text` starts with: up to its first
/// whitespace, or through its first path separator, where it could
/// break again.
fn word_width(text: &str) -> usize {
    let mut width = 0;
    for c in text.chars() {
        if c.is_whitespace() {
            break;
        }
        width += c.width().unwrap_or(0);
        if matches!(c, '/' | '\\') {
            break;
        }
    }
    width
}

/// Byte offsets where each row of `text` after its first starts, for a
/// first row `first` columns wide and the rest `rest` wide.
pub(super) fn row_starts(text: &str, first: usize, rest: usize) -> Vec<usize> {
    let mut starts = Vec::new();
    each_row_start(text, first, rest, |start| starts.push(start));
    starts
}

/// How many rows [`row_starts`] lays `text` out in.
pub(super) fn row_count(text: &str, first: usize, rest: usize) -> usize {
    let mut rows = 1;
    each_row_start(text, first, rest, |_| rows += 1);
    rows
}

/// Rows of `text` led by `lead` columns of indent, in a view `width`
/// wide, as [`lead_rows`] draws them.
pub(super) fn lead_row_count(text: &str, lead: usize, width: usize) -> usize {
    if lead + display_width(text) <= width {
        return 1;
    }
    let indent = (lead + leading_width(text)).min(width / 2);
    row_count(
        text,
        width.saturating_sub(lead),
        width.saturating_sub(indent),
    )
}

/// `spans`, a line's text, led by `lead` columns of indent and wrapped to
/// `width` with a hanging indent, each piece keeping its style.
pub(super) fn lead_rows<'a>(spans: Vec<Span<'a>>, lead: usize, width: usize) -> Vec<Line<'a>> {
    let first = " ".repeat(lead);
    let text: String = spans.iter().map(|span| &*span.content).collect();
    if lead + display_width(&text) <= width {
        let mut row = Vec::with_capacity(spans.len() + 1);
        row.push(Span::raw(first));
        row.extend(spans);
        return vec![Line::from(row)];
    }
    let indent = (lead + leading_width(&text)).min(width / 2);
    let starts = row_starts(
        &text,
        width.saturating_sub(lead),
        width.saturating_sub(indent),
    );
    cut_rows(spans, &starts, (&first, &" ".repeat(indent)))
}

/// How many rows [`hang_wrap`] breaks `line` into.
pub(super) fn hang_row_count(line: &Line<'_>, width: usize) -> usize {
    if line.width() <= width {
        return 1;
    }
    let text: String = line.spans.iter().map(|span| &*span.content).collect();
    let indent = hanging_indent(&text, width);
    row_count(&text, width, width.saturating_sub(indent))
}

/// Break `line` into rows at most `width` columns wide at word and path
/// boundaries, each row after the first indented under its text.
pub(super) fn hang_wrap<'a>(line: Line<'a>, width: usize) -> Vec<Line<'a>> {
    if line.width() <= width {
        return vec![line];
    }
    let text: String = line.spans.iter().map(|span| &*span.content).collect();
    let indent = hanging_indent(&text, width);
    let starts = row_starts(&text, width, width.saturating_sub(indent));
    cut_rows(line.spans, &starts, ("", &" ".repeat(indent)))
}

/// `spans` cut into rows where each row after the first starts (byte
/// offsets into their joined text): the first row led by `first`, the
/// rest by `pad`, each piece keeping its span's style and each row
/// without the whitespace it broke at.
fn cut_rows<'a>(
    spans: Vec<Span<'a>>,
    starts: &[usize],
    (first, pad): (&str, &str),
) -> Vec<Line<'a>> {
    let total: usize = spans.iter().map(|span| span.content.len()).sum();
    let mut rows: Vec<Line<'a>> = Vec::with_capacity(starts.len() + 1);
    let mut current: Vec<Span<'a>> = Vec::new();
    if !first.is_empty() {
        current.push(Span::raw(first.to_string()));
    }
    let mut ends = starts.iter().copied();
    let mut end = ends.next().unwrap_or(total);
    let mut offset = 0;
    for span in spans {
        let content = &*span.content;
        let mut from = 0;
        while offset + content.len() > end {
            let cut = end - offset;
            if cut > from {
                current.push(Span::styled(content[from..cut].to_string(), span.style));
            }
            trim_row_end(&mut current);
            rows.push(Line::from(std::mem::take(&mut current)));
            current.push(Span::raw(pad.to_string()));
            from = cut;
            end = ends.next().unwrap_or(total);
        }
        if content.len() > from {
            current.push(Span::styled(content[from..].to_string(), span.style));
        }
        offset += content.len();
    }
    trim_row_end(&mut current);
    rows.push(Line::from(current));
    rows
}

/// Drop the whitespace a row ends with, where it broke.
fn trim_row_end(row: &mut Vec<Span<'_>>) {
    while let Some(last) = row.last_mut() {
        let kept = last.content.trim_end().len();
        if kept > 0 {
            if kept < last.content.len() {
                last.content = last.content[..kept].to_string().into();
            }
            return;
        }
        row.pop();
    }
}
