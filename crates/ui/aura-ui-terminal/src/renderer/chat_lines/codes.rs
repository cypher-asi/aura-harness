//! Agent codes in the chat's flowing text made links: drawn in the accent
//! color, each with a link to its agent (see `app::agent_links`).
//!
//! It runs over a block's lines once they are laid out, so every way text
//! reaches the chat (replies, the user's messages, channel posts, a reply
//! still streaming) gets it. Only prose rows, the user's and the agents'
//! flowing text, are looked at: code blocks, tables, tool output and
//! notices are not prose and stay plain. So do inline code and the text
//! of a link, whose spans are left as they are.
//!
//! Running it again over lines it already ran over changes nothing: a
//! code that is a link already overlaps its own hit.

use super::stream::Laid;
use crate::app::agent_links::{AgentCodes, AGENT_LINK_SCHEME};
use crate::app::LinkHit;
use crate::renderer::markdown::is_inline_code;
use crate::renderer::text::display_width;
use crate::Theme;
use ratatui::text::{Line, Span};
use std::sync::Arc;

/// A code found on a line: which span holds it, where in that span's
/// text, its first column on the line, and its agent.
struct Found<'a> {
    span: usize,
    range: std::ops::Range<usize>,
    column: u16,
    id: &'a str,
}

/// Make the known agent codes on `laid`'s prose rows links.
pub(super) fn link_agent_codes(laid: &mut Laid, codes: &AgentCodes, theme: &Theme) {
    if codes.is_empty() {
        return;
    }
    let mut next = LinkHit::numbers(&laid.links);
    for line_index in 0..laid.lines.len() {
        if !matches!(laid.prose.get(line_index), Some(Some(_))) {
            continue;
        }
        let found = codes_on(
            &laid.lines[line_index],
            line_index,
            &laid.links,
            codes,
            theme,
        );
        if found.is_empty() {
            continue;
        }
        for code in &found {
            let width = span_width(&laid.lines[line_index], code);
            laid.links.push(LinkHit {
                line: line_index,
                x: code.column,
                width,
                link: next,
                url: Arc::from(format!("{AGENT_LINK_SCHEME}{}", code.id)),
            });
            next += 1;
        }
        split_codes(&mut laid.lines[line_index], &found, theme);
    }
}

/// Columns the code `found` takes.
fn span_width(line: &Line<'_>, found: &Found<'_>) -> u16 {
    let text = &line.spans[found.span].content[found.range.clone()];
    u16::try_from(display_width(text)).unwrap_or(u16::MAX)
}

/// The known codes on `line`, line `index` of the block, that are in a
/// span neither inline code nor already part of a link in `links`.
fn codes_on<'a>(
    line: &Line<'_>,
    index: usize,
    links: &[LinkHit],
    codes: &'a AgentCodes,
    theme: &Theme,
) -> Vec<Found<'a>> {
    let text: String = line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    let found = codes.find_in(&text);
    if found.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (range, id) in found {
        let Some((span, start)) = span_holding(line, range.clone()) else {
            continue;
        };
        if is_inline_code(line.spans[span].style, theme) {
            continue;
        }
        let column = u16::try_from(display_width(&text[..range.start])).unwrap_or(u16::MAX);
        let width = u16::try_from(display_width(&text[range.clone()])).unwrap_or(u16::MAX);
        let linked = links.iter().any(|hit| {
            hit.line == index && hit.x < column.saturating_add(width) && column < hit.x + hit.width
        });
        if !linked {
            out.push(Found {
                span,
                range: range.start - start..range.end - start,
                column,
                id,
            });
        }
    }
    out
}

/// The span of `line` holding all of bytes `range` of the line's text, and
/// where that span's text starts; `None` for a range across spans.
fn span_holding(line: &Line<'_>, range: std::ops::Range<usize>) -> Option<(usize, usize)> {
    let mut start = 0;
    for (index, span) in line.spans.iter().enumerate() {
        let end = start + span.content.len();
        if range.start >= start && range.end <= end {
            return Some((index, start));
        }
        start = end;
    }
    None
}

/// Cut each code in `found` out of its span into one of its own, in the
/// accent color over the span's style.
fn split_codes(line: &mut Line<'static>, found: &[Found<'_>], theme: &Theme) {
    let old = std::mem::take(&mut line.spans);
    for (index, span) in old.into_iter().enumerate() {
        let mut cuts = found.iter().filter(|code| code.span == index).peekable();
        if cuts.peek().is_none() {
            line.spans.push(span);
            continue;
        }
        let text = span.content.as_ref();
        let mut at = 0;
        for code in cuts {
            if code.range.start > at {
                line.spans.push(Span::styled(
                    text[at..code.range.start].to_string(),
                    span.style,
                ));
            }
            let style = span.style.fg(theme.colors.success);
            line.spans
                .push(Span::styled(text[code.range.clone()].to_string(), style));
            at = code.range.end;
        }
        if at < text.len() {
            line.spans
                .push(Span::styled(text[at..].to_string(), span.style));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::AgentSummary;
    use ratatui::style::Style;

    fn codes() -> AgentCodes {
        let agent = |id: &str, code: &str| AgentSummary {
            id: id.to_string(),
            code: Some(code.to_string()),
            ..AgentSummary::default()
        };
        AgentCodes::of(&[agent("a1", "RUS207"), agent("b2", "FEN6")])
    }

    fn prose(lines: Vec<Line<'static>>) -> Laid {
        Laid {
            prose: vec![Some(0); lines.len()],
            lines,
            ..Laid::default()
        }
    }

    #[test]
    fn codes_become_accent_links_and_the_rest_keeps_its_style() {
        let theme = Theme::default();
        let base = Style::default().fg(theme.colors.text);
        let mut laid = prose(vec![Line::from(Span::styled(
            "ask RUS207 and @FEN6 now",
            base,
        ))]);
        link_agent_codes(&mut laid, &codes(), &theme);
        let spans: Vec<(&str, Style)> = laid.lines[0]
            .spans
            .iter()
            .map(|span| (span.content.as_ref(), span.style))
            .collect();
        let accent = base.fg(theme.colors.success);
        assert_eq!(
            spans,
            [
                ("ask ", base),
                ("RUS207", accent),
                (" and ", base),
                ("@FEN6", accent),
                (" now", base)
            ]
        );
        let links: Vec<(u16, u16, &str)> = laid
            .links
            .iter()
            .map(|hit| (hit.x, hit.width, hit.url.as_ref()))
            .collect();
        assert_eq!(links, [(4, 6, "aura-agent:a1"), (15, 5, "aura-agent:b2")]);
        assert_ne!(laid.links[0].link, laid.links[1].link);

        // Again changes nothing.
        let before = laid.lines.clone();
        link_agent_codes(&mut laid, &codes(), &theme);
        assert_eq!(laid.lines, before);
        assert_eq!(laid.links.len(), 2);
    }

    #[test]
    fn inline_code_links_and_rows_that_are_not_prose_stay_plain() {
        let theme = Theme::default();
        let code = Style::default()
            .fg(theme.colors.secondary)
            .bg(theme.colors.surface);
        let mut laid = prose(vec![
            Line::from(vec![Span::raw("see "), Span::styled("RUS207", code)]),
            Line::from(Span::raw("RUS207 in a link")),
            Line::from(Span::raw("RUS207 in a code block")),
        ]);
        laid.links.push(LinkHit {
            line: 1,
            x: 0,
            width: 6,
            link: 0,
            url: Arc::from("https://x.dev"),
        });
        laid.prose[2] = None;
        link_agent_codes(&mut laid, &codes(), &theme);
        assert_eq!(laid.links.len(), 1, "{:?}", laid.links);
        for line in &laid.lines {
            assert!(
                line.spans
                    .iter()
                    .all(|span| span.style.fg != Some(theme.colors.success)),
                "{line:?}"
            );
        }
    }
}
