//! Agent codes and names in the chat's flowing text made links, as the
//! terminal's chat makes them (`chat_lines::codes`): secondary terminal
//! text, each linking to `aura-agent:<id>`. Only prose is looked at, and
//! in it neither the text of a link nor a code inside longer terminal
//! text (inline code, a path). The front end lays these elements out
//! itself, so a code is set in the terminal face here too.

use crate::app::agent_links::{agent_link_url, AgentCodes};
use crate::renderer::chat_lines::codes::is_accepted;
use crate::renderer::markdown::DocText;
use crate::view::chat::{Element, Span};
use crate::Theme;
use std::ops::Range;
use std::sync::Arc;

/// Make the known agent codes and names in `text`'s prose links.
pub(super) fn link_codes(text: &mut DocText, codes: &AgentCodes, theme: &Theme) {
    if codes.is_empty() {
        return;
    }
    let DocText { elements, links } = text;
    for element in elements {
        let (Element::Paragraph(spans)
        | Element::Heading { spans, .. }
        | Element::List { spans, .. }
        | Element::Quote { spans, .. }) = element
        else {
            continue;
        };
        *spans = split_codes(std::mem::take(spans), (codes, links), theme);
    }
}

/// Make the sender's name on the header among `elements`, if any, a link
/// to their agent's chat when `codes` names one agent by it, its URL put
/// after the block's `links`. The user's name is never one.
pub(super) fn link_sender(elements: &mut [Element], links: &mut Vec<Arc<str>>, codes: &AgentCodes) {
    let Some(Element::Header {
        sender, user, link, ..
    }) = elements.first_mut()
    else {
        return;
    };
    let Some(id) = (!*user).then(|| codes.sender_id(sender)).flatten() else {
        return;
    };
    *link = Some(links.len());
    links.push(agent_link_url(id));
}

/// `spans` with each accepted code or name cut out into a link of its
/// own, in secondary terminal text.
fn split_codes(
    spans: Vec<Span>,
    (codes, links): (&AgentCodes, &mut Vec<Arc<str>>),
    theme: &Theme,
) -> Vec<Span> {
    let text: String = spans.iter().map(|span| span.text.as_str()).collect();
    let ranges = span_ranges(&spans);
    let found: Vec<(Range<usize>, &str)> = codes
        .find_in(&text)
        .into_iter()
        .filter(|(range, _)| {
            let in_link = ranges.iter().zip(&spans).any(|((span, _), whole)| {
                whole.link.is_some() && span.start < range.end && range.start < span.end
            });
            !in_link && is_accepted(range, &ranges)
        })
        .collect();
    if found.is_empty() {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len() + found.len() * 2);
    let mut start = 0;
    let mut placed: Vec<Option<usize>> = vec![None; found.len()];
    for span in spans {
        let end = start + span.text.len();
        for (from, to) in cuts(start..end, &found) {
            let piece = span.text[from - start..to - start].to_string();
            let Some(index) = found
                .iter()
                .position(|(range, _)| range.start <= from && to <= range.end)
            else {
                out.push(Span {
                    text: piece,
                    ..span.clone()
                });
                continue;
            };
            let link = *placed[index].get_or_insert_with(|| {
                links.push(agent_link_url(found[index].1));
                links.len() - 1
            });
            let mut style = span.style;
            style.fg = Some(theme.colors.secondary);
            style.code = true;
            out.push(Span {
                text: piece,
                style,
                link: Some(link),
            });
        }
        start = end;
    }
    out
}

/// Each span's byte range in the element's text, and whether it is
/// terminal text.
fn span_ranges(spans: &[Span]) -> Vec<(Range<usize>, bool)> {
    let mut start = 0;
    spans
        .iter()
        .map(|span| {
            let end = start + span.text.len();
            let range = start..end;
            start = end;
            (range, span.style.code)
        })
        .collect()
}

/// `span` cut at the edges of the `found` ranges inside it, as pieces.
fn cuts(span: Range<usize>, found: &[(Range<usize>, &str)]) -> Vec<(usize, usize)> {
    let mut at = vec![span.start, span.end];
    for (range, _) in found {
        at.extend(
            [range.start, range.end]
                .into_iter()
                .filter(|&cut| span.start < cut && cut < span.end),
        );
    }
    at.sort_unstable();
    at.dedup();
    at.windows(2).map(|pair| (pair[0], pair[1])).collect()
}

#[cfg(test)]
#[path = "codes_tests.rs"]
mod tests;
