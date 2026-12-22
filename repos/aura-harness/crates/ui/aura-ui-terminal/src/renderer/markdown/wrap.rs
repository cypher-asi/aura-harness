//! Word wrapping for styled spans.

use super::inline::Linked;
use crate::renderer::text::{display_width, Measure};
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use std::ops::Range;

/// A piece of text in one style, and the link it is part of, if any.
type Piece = (String, Style, Option<usize>);

/// A run within a piece. A word can span several runs, e.g. `**bold**,`.
struct Run<'a> {
    text: &'a str,
    piece: &'a Piece,
    is_space: bool,
    width: f32,
}

/// Where a link fell in wrapped lines: one per line it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkPiece {
    /// Which of the wrapped lines
    pub(crate) line: usize,
    /// Display columns, the line's prefix counted
    pub(crate) columns: Range<u16>,
    /// Which link, as numbered in the [`Linked`] wrapped
    pub(crate) link: usize,
}

/// Wrap `spans` into lines at most `width` display columns wide, text
/// as wide as `measure` makes it.
///
/// The first line starts with `first_prefix` and every later line with
/// `rest_prefix`; prefixes stay on the grid and count against `width`.
/// Words only split when they are wider than a whole line. A `width` of 0
/// means unbounded.
pub(crate) fn wrap_spans(
    spans: &[Span<'static>],
    width: usize,
    prefixes: (&[Span<'static>], &[Span<'static>]),
    measure: Measure,
) -> Vec<Line<'static>> {
    let pieces = spans
        .iter()
        .map(|span| (span.content.to_string(), span.style, None))
        .collect();
    wrap_pieces(pieces, width, prefixes, measure).0
}

/// [`wrap_spans`] for `linked` spans, with where each link fell.
pub(crate) fn wrap_linked(
    linked: Linked,
    width: usize,
    prefixes: (&[Span<'static>], &[Span<'static>]),
    measure: Measure,
) -> (Vec<Line<'static>>, Vec<LinkPiece>) {
    let pieces = linked
        .spans
        .into_iter()
        .zip(linked.links)
        .map(|(span, link)| (span.content.into_owned(), span.style, link))
        .collect();
    wrap_pieces(pieces, width, prefixes, measure)
}

fn wrap_pieces(
    pieces: Vec<Piece>,
    width: usize,
    (first_prefix, rest_prefix): (&[Span<'static>], &[Span<'static>]),
    measure: Measure,
) -> (Vec<Line<'static>>, Vec<LinkPiece>) {
    let mut wrapper = Wrapper {
        lines: Vec::new(),
        links: Vec::new(),
        current: Vec::new(),
        current_width: 0.0,
        available: 0.0,
        width,
        rest_prefix,
        measure,
    };
    wrapper.start_line(first_prefix);

    // Measure adjacent spans of identical style and link as one, even
    // when an input boundary falls inside a grapheme.
    let mut pieces = pieces;
    pieces.retain(|p| !p.0.is_empty());
    pieces.dedup_by(|next, prev| {
        if next.1 != prev.1 || next.2 != prev.2 {
            return false;
        }
        prev.0.push_str(&next.0);
        true
    });
    wrapper.words(&pieces);
    wrapper.finish()
}

impl Wrapper<'_> {
    fn words(&mut self, pieces: &[Piece]) {
        let runs = tokenize(pieces, self.measure);
        let mut pending_space = None;
        for token in runs.chunk_by(|a, b| a.is_space == b.is_space) {
            let width: f32 = token.iter().map(|run| run.width).sum();
            if token[0].is_space {
                if self.current_width > 0.0 {
                    pending_space = Some((token, width));
                }
                continue;
            }
            let space_width = pending_space.as_ref().map_or(0.0, |(_, width)| *width);
            if self.current_width > 0.0 && self.current_width + space_width + width > self.available
            {
                self.break_line();
                pending_space = None;
            } else if let Some((space, space_width)) = pending_space.take() {
                self.push_token(space, space_width);
            }
            if width > self.available {
                self.push_split(token);
            } else {
                self.push_token(token, width);
            }
        }
    }
}

struct Wrapper<'p> {
    lines: Vec<Line<'static>>,
    links: Vec<LinkPiece>,
    current: Vec<Piece>,
    current_width: f32,
    available: f32,
    width: usize,
    rest_prefix: &'p [Span<'static>],
    measure: Measure,
}

impl Wrapper<'_> {
    #[allow(clippy::cast_precision_loss)]
    fn start_line(&mut self, prefix: &[Span<'static>]) {
        let prefix_width: usize = prefix.iter().map(Span::width).sum();
        self.current = prefix
            .iter()
            .map(|span| (span.content.to_string(), span.style, None))
            .collect();
        self.current_width = 0.0;
        self.available = if self.width == 0 {
            f32::INFINITY
        } else {
            self.width.saturating_sub(prefix_width).max(1) as f32
        };
    }

    fn break_line(&mut self) {
        self.end_line();
        self.start_line(self.rest_prefix);
    }

    fn push_token(&mut self, token: &[Run<'_>], width: f32) {
        for run in token {
            push_piece(&mut self.current, run.text, run.piece.1, run.piece.2);
        }
        self.current_width += width;
    }

    /// Hard-break a word that is wider than a whole line.
    fn push_split(&mut self, token: &[Run<'_>]) {
        for run in token {
            let (_, style, link) = *run.piece;
            for c in run.text.chars() {
                let mut buf = [0u8; 4];
                let c = c.encode_utf8(&mut buf);
                let char_width = self.measure.width(c, style);
                if self.current_width > 0.0 && self.current_width + char_width > self.available {
                    self.break_line();
                }
                push_piece(&mut self.current, c, style, link);
                self.current_width += char_width;
            }
        }
    }

    /// Put the line so far after the others, noting where its links are.
    fn end_line(&mut self) {
        let pieces = std::mem::take(&mut self.current);
        let line = self.lines.len();
        let mut column = 0u16;
        for (text, _, link) in &pieces {
            let width = u16::try_from(display_width(text)).unwrap_or(u16::MAX);
            let end = column.saturating_add(width);
            if let Some(link) = *link {
                match self.links.last_mut() {
                    Some(last)
                        if last.line == line && last.link == link && last.columns.end == column =>
                    {
                        last.columns.end = end;
                    }
                    _ => self.links.push(LinkPiece {
                        line,
                        columns: column..end,
                        link,
                    }),
                }
            }
            column = end;
        }
        self.lines.push(to_line(pieces));
    }

    fn finish(mut self) -> (Vec<Line<'static>>, Vec<LinkPiece>) {
        self.end_line();
        (self.lines, self.links)
    }
}

/// Borrow each run instead of allocating a string and a vector per word
/// and per space on every frame of a growing paragraph.
fn tokenize(pieces: &[Piece], measure: Measure) -> Vec<Run<'_>> {
    let mut runs = Vec::new();
    for piece in pieces {
        let mut rest = piece.0.as_str();
        while let Some(first) = rest.chars().next() {
            let is_space = first.is_whitespace();
            let end = rest
                .find(|c: char| c.is_whitespace() != is_space)
                .unwrap_or(rest.len());
            let (text, tail) = rest.split_at(end);
            runs.push(Run {
                text,
                piece,
                is_space,
                width: measure.width(text, piece.1),
            });
            rest = tail;
        }
    }
    runs
}

/// Append `text`, merging it into the last piece when the style and the
/// link match.
fn push_piece(pieces: &mut Vec<Piece>, text: &str, style: Style, link: Option<usize>) {
    match pieces.last_mut() {
        Some((last, last_style, last_link)) if *last_style == style && *last_link == link => {
            last.push_str(text);
        }
        _ => pieces.push((text.to_string(), style, link)),
    }
}

/// The line of `pieces`, adjacent pieces of one style in one span as a
/// link's edge no longer matters once it is noted.
fn to_line(pieces: Vec<Piece>) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::with_capacity(pieces.len());
    for (text, style, _) in pieces {
        match spans.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push_str(&text),
            _ => spans.push(Span::styled(text, style)),
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_words_keep_styles_and_link_columns_across_span_boundaries() {
        let plain = Style::default();
        let bold = plain.add_modifier(ratatui::style::Modifier::BOLD);
        let pieces = vec![
            ("a\u{2003}".into(), plain, None),
            ("中".into(), bold, Some(0)),
            ("".into(), plain, None),
            ("文".into(), bold, Some(0)),
            (",".into(), plain, Some(0)),
        ];
        let (lines, links) = wrap_pieces(pieces, 5, (&[], &[]), Measure::GRID);
        assert_eq!(
            lines,
            [
                Line::from("a"),
                Line::from(vec![Span::styled("中文", bold), Span::raw(",")])
            ]
        );
        assert_eq!(
            links,
            [LinkPiece {
                line: 1,
                columns: 0..5,
                link: 0
            }]
        );
    }
}
