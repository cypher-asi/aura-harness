//! Agent codes and names in the chat's flowing text made links: drawn as
//! secondary terminal text (`design::terminal_text`), as the other
//! identifiers in prose are, each with a link to its agent (see
//! `app::agent_links`).
//!
//! It runs over a block's lines once they are laid out, so every way text
//! reaches the chat (replies, the user's messages, channel posts, a reply
//! still streaming) gets it. Only prose rows, the user's and the agents'
//! flowing text, are looked at: code blocks, tables, tool output and
//! notices are not prose and stay plain. So do the text of a link and a
//! code inside longer terminal text (inline code, a path); see
//! [`is_accepted`].
//!
//! The lines are wrapped already, so where a proportional face measured
//! them (`!grid`) a code only takes the secondary gray: setting it in the
//! terminal face would change its width.
//!
//! Running it again over lines it already ran over changes nothing: a
//! code that is a link already overlaps its own hit.

use super::stream::Laid;
use crate::app::agent_links::{AgentCodes, AGENT_LINK_SCHEME};
use crate::app::LinkHit;
use crate::design::{is_terminal_text, terminal_text};
use crate::renderer::text::display_width;
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::ops::Range;
use std::sync::Arc;

/// Whether a found code or name at `range` of a line's text is made a
/// link, given its spans' byte ranges and whether each is terminal text:
/// not when terminal text runs past it on either side, as a code inside
/// inline code or a path does. Terminal text inside it (a name whose
/// `#401` was styled, a backticked code) is fine.
pub(super) fn is_accepted(range: &Range<usize>, spans: &[(Range<usize>, bool)]) -> bool {
    spans.iter().all(|(span, terminal)| {
        let overlaps = span.start < range.end && range.start < span.end;
        let runs_past = span.start < range.start || span.end > range.end;
        !(overlaps && *terminal && runs_past)
    })
}

/// Make the known agent codes and names on `laid`'s prose rows links, in
/// the terminal face when the lines are laid out on the `grid`.
pub(super) fn link_agent_codes(laid: &mut Laid, codes: &AgentCodes, (theme, grid): (&Theme, bool)) {
    if codes.is_empty() {
        return;
    }
    let mut next = LinkHit::numbers(&laid.links);
    for line_index in 0..laid.lines.len() {
        if !matches!(laid.prose.get(line_index), Some(Some(_))) {
            continue;
        }
        let line = &laid.lines[line_index];
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        let found = codes_on(line, &text, (line_index, &laid.links), codes);
        if found.is_empty() {
            continue;
        }
        for (range, id) in &found {
            laid.links.push(LinkHit {
                line: line_index,
                x: columns(&text[..range.start]),
                width: columns(&text[range.clone()]),
                link: next,
                url: Arc::from(format!("{AGENT_LINK_SCHEME}{id}")),
            });
            next += 1;
        }
        let ranges: Vec<Range<usize>> = found.into_iter().map(|(range, _)| range).collect();
        let style = |rest: Style| {
            if is_terminal_text(rest) {
                rest
            } else if grid {
                terminal_text(theme, rest)
            } else {
                rest.fg(theme.colors.secondary)
            }
        };
        restyle(&mut laid.lines[line_index], &ranges, style);
    }
}

/// Columns `text` takes.
fn columns(text: &str) -> u16 {
    u16::try_from(display_width(text)).unwrap_or(u16::MAX)
}

/// The known codes and names on `line` (whose text is `text`), line
/// `index` of the block, that [`is_accepted`] and that are not already
/// part of a link in `links`.
fn codes_on<'a>(
    line: &Line<'_>,
    text: &str,
    (index, links): (usize, &[LinkHit]),
    codes: &'a AgentCodes,
) -> Vec<(Range<usize>, &'a str)> {
    let found = codes.find_in(text);
    if found.is_empty() {
        return Vec::new();
    }
    let spans = span_ranges(line);
    found
        .into_iter()
        .filter(|(range, _)| {
            let column = columns(&text[..range.start]);
            let width = columns(&text[range.clone()]);
            let linked = links.iter().any(|hit| {
                hit.line == index
                    && hit.x < column.saturating_add(width)
                    && column < hit.x.saturating_add(hit.width)
            });
            !linked && is_accepted(range, &spans)
        })
        .collect()
}

/// Each span of `line`'s byte range in the line's text, and whether it is
/// terminal text.
fn span_ranges(line: &Line<'_>) -> Vec<(Range<usize>, bool)> {
    let mut start = 0;
    line.spans
        .iter()
        .map(|span| {
            let end = start + span.content.len();
            let range = start..end;
            start = end;
            (range, is_terminal_text(span.style))
        })
        .collect()
}

/// Cut `line`'s spans at the edges of `ranges` (in order, apart), giving
/// each piece inside one `style` of its own style.
fn restyle(line: &mut Line<'static>, ranges: &[Range<usize>], style: impl Fn(Style) -> Style) {
    let old = std::mem::take(&mut line.spans);
    let mut start = 0;
    for span in old {
        let end = start + span.content.len();
        let mut cuts = vec![start, end];
        for range in ranges {
            cuts.extend(
                [range.start, range.end]
                    .into_iter()
                    .filter(|&at| start < at && at < end),
            );
        }
        cuts.sort_unstable();
        cuts.dedup();
        for piece in cuts.windows(2) {
            let (from, to) = (piece[0], piece[1]);
            let inside = ranges
                .iter()
                .any(|range| range.start <= from && to <= range.end);
            let piece_style = if inside {
                style(span.style)
            } else {
                span.style
            };
            let text = &span.content[from - start..to - start];
            line.spans.push(Span::styled(text.to_string(), piece_style));
        }
        start = end;
    }
}
