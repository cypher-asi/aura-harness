//! File links in a block's text given their owners, as the terminal's
//! chat gives them (`chat_lines::file_owners`): each paragraph, list
//! item, heading or quoted line is read as one, its agent links the
//! agents it names, and `author` wrote it.

use crate::app::file_links::{owned_links, Placed};
use crate::renderer::markdown::DocText;
use crate::view::chat::{Element, Span};
use std::ops::Range;

/// Give the file links of `text` their owners.
pub(super) fn own_links(text: &mut DocText, author: Option<&str>) {
    let DocText { elements, links } = text;
    for element in elements.iter() {
        let (Element::Paragraph(spans)
        | Element::Heading { spans, .. }
        | Element::List { spans, .. }
        | Element::Quote { spans, .. }) = element
        else {
            continue;
        };
        let (joined, ranges) = placed_links(spans);
        let placed: Vec<Placed<'_>> = ranges
            .into_iter()
            .filter_map(|(link, range)| {
                Some(Placed {
                    link,
                    range,
                    url: links.get(link)?,
                })
            })
            .collect();
        for (link, url) in owned_links(&joined, &placed, author) {
            if let Some(slot) = links.get_mut(link) {
                *slot = url;
            }
        }
    }
}

/// The text of `spans`, and the bytes of each link's first piece in it.
fn placed_links(spans: &[Span]) -> (String, Vec<(usize, Range<usize>)>) {
    let mut text = String::new();
    let mut ranges: Vec<(usize, Range<usize>)> = Vec::new();
    for span in spans {
        let range = text.len()..text.len() + span.text.len();
        text.push_str(&span.text);
        let Some(link) = span.link else {
            continue;
        };
        match ranges.iter_mut().find(|(known, _)| *known == link) {
            Some((_, known)) if known.end == range.start => known.end = range.end,
            Some(_) => {}
            None => ranges.push((link, range)),
        }
    }
    (text, ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::file_links::file_link_target;
    use crate::view::chat::SpanStyle;
    use std::sync::Arc;

    fn span(text: &str, link: Option<usize>) -> Span {
        Span {
            text: text.into(),
            style: SpanStyle::default(),
            link,
        }
    }

    #[test]
    fn a_path_in_a_paragraph_takes_the_agent_it_names_then_the_author() {
        let mut text = DocText {
            elements: vec![
                Element::Paragraph(vec![
                    span("The plan is at ", None),
                    span("x.plan.md", Some(0)),
                    span(" in ", None),
                    span("RUS765", Some(1)),
                    span("'s checkout.", None),
                ]),
                Element::Paragraph(vec![span("a.rs", Some(2))]),
            ],
            links: vec![
                Arc::from("aura-file:x.plan.md"),
                Arc::from("aura-agent:r765"),
                Arc::from("aura-file:a.rs"),
            ],
        };
        own_links(&mut text, Some("coo2"));
        let owners = |link: usize| file_link_target(&text.links[link]).unwrap().owners;
        assert_eq!(owners(0), ["r765", "coo2"]);
        assert_eq!(owners(2), ["coo2"]);
        assert_eq!(text.links[1].as_ref(), "aura-agent:r765");
    }
}
