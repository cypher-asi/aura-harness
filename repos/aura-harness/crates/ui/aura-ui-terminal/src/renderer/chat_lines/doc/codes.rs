//! Agent codes in the chat's flowing text made links, as the terminal's
//! chat makes them (`chat_lines::codes`): in the accent color, each
//! linking to `aura-agent:<id>`. Only prose is looked at, and in it
//! neither inline code nor the text of a link.

use crate::app::agent_links::{AgentCodes, AGENT_LINK_SCHEME};
use crate::renderer::markdown::DocText;
use crate::view::chat::{Element, Span};
use crate::Theme;
use std::sync::Arc;

/// Make the known agent codes in `text`'s prose links.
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

/// `spans` with each code in a plain one cut out into a link of its own.
fn split_codes(
    spans: Vec<Span>,
    (codes, links): (&AgentCodes, &mut Vec<Arc<str>>),
    theme: &Theme,
) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    for span in spans {
        let found = if span.style.code || span.link.is_some() {
            Vec::new()
        } else {
            codes.find_in(&span.text)
        };
        if found.is_empty() {
            out.push(span);
            continue;
        }
        let mut at = 0;
        for (range, id) in found {
            if range.start > at {
                out.push(Span::plain(&span.text[at..range.start], span.style));
            }
            let mut style = span.style;
            style.fg = Some(theme.colors.success);
            out.push(Span {
                text: span.text[range.clone()].to_string(),
                style,
                link: Some(links.len()),
            });
            links.push(Arc::from(format!("{AGENT_LINK_SCHEME}{id}")));
            at = range.end;
        }
        if at < span.text.len() {
            out.push(Span::plain(&span.text[at..], span.style));
        }
    }
    out
}
